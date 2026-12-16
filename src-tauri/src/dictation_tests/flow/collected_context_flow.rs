//! DanyWhere: a dictation with collected context, as a whole: the end
//! shortcut says whether the pieces go along, beside "Send Context"; they
//! are taken when the recording ends, go out with the request on every way,
//! and History keeps what went along. Fakes as in the other flow tests, real
//! History, a real collection in a folder of its own, and real
//! post-processing against a local server.

use std::path::Path;

use super::*;
use crate::dictation_tests::fakes::Gate;
use danywhere_core::collected_context::ContextPiece;
use danywhere_core::context_collection::{
    CollectedPieces, ContextCollection, NewPiece, NoCollection,
};
use danywhere_core::dictation_flow::instruction::{begin, Cut, InstructionSlot};

const LONG: Duration = Duration::from_secs(10);

/// The two pieces' texts, and one added while a dictation is computed.
const FIRST: &str = "Kranichzug über dem Moor, Abfahrt 6:15";
const SECOND: &str = "Rückfahrt mit der Kleinbahn";
const ADDED_LATER: &str = "Moorlaterne nicht vergessen";

/// Words of the pieces that no log line and no notice may hold.
const MARKERS: [&str; 3] = ["Kranichzug", "Kleinbahn", "Moorlaterne"];

/// The two pieces as the request carries them in its section `context`.
const PIECES_BLOCK: &str = "<data>\n<piece number=\"1\" from=\"Vogelwarte\">\nKranichzug über dem Moor, Abfahrt 6:15\n</piece>\n<piece number=\"2\">\nRückfahrt mit der Kleinbahn\n</piece>\n</data>";

/// The two pieces as History keeps them.
fn two_pieces() -> Vec<ContextPiece> {
    vec![
        ContextPiece {
            text: FIRST.to_string(),
            app: Some("Vogelwarte".to_string()),
        },
        ContextPiece {
            text: SECOND.to_string(),
            app: None,
        },
    ]
}

/// The collection of a folder of its own, holding the two pieces.
pub(super) fn collection_in(dir: &Path) -> ContextCollection {
    let (collection, opened) = danywhere_storage::context_file::open(dir);
    assert_eq!(
        opened,
        danywhere_core::context_collection::Opened::Fresh,
        "a new folder"
    );
    for (at, (text, app)) in [(FIRST, Some("Vogelwarte")), (SECOND, None)]
        .into_iter()
        .enumerate()
    {
        collection
            .add(
                NewPiece {
                    text: text.to_string(),
                    app_name: app.map(str::to_string),
                    app_id: app.map(|_| "org.example.vogelwarte".to_string()),
                    window_title: Some("Beobachtungen".to_string()),
                },
                1_795_300_000_000 + at as i64,
            )
            .expect("added");
    }
    collection
}

/// The snapshot of a dictation with `settings` that ends as `end`, in the
/// profile in use, taking its pieces from `collected` as the recording
/// ends.
pub(super) fn taking(
    settings: AppSettings,
    end: EndChoice,
    collected: &dyn CollectedPieces,
) -> DictationSnapshot {
    let mut stored = settings;
    ensure_profiles(&mut stored);
    build(SnapshotInputs {
        recording_began_ms: 0,
        stored: &stored,
        own_profile: None,
        end: &end,
        binding_id: START,
        transcribed_with_end_values: false,
        streaming: false,
        session: 1,
        cancel_generation: 0,
        collected,
    })
}

/// `settings` whose end, hold and instruction shortcuts all send context
/// as `send_context` says and the collected context as `send_collected`
/// says.
pub(super) fn with_boxes(
    mut settings: AppSettings,
    send_context: bool,
    send_collected: bool,
) -> AppSettings {
    for shortcut in settings
        .end_keys
        .iter_mut()
        .chain(settings.hold_keys.iter_mut())
        .chain(settings.instruction_keys.iter_mut())
    {
        shortcut.send_context = send_context;
        shortcut.send_collected_context = send_collected;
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

/// The section `context` of the two pieces, without a spoken instruction,
/// as a request with `settings` carries it (`llm_request`).
fn context_section(settings: &AppSettings) -> String {
    use danywhere_core::llm_request::{self, Answering, Contents, Part, PartKind};
    let parts = [Part {
        kind: PartKind::Spoken,
        text: "hello",
    }];
    let (_, message) = llm_request::build(
        &Contents {
            id: llm_request::id_of(settings),
            prompts: &[],
            terms: &[],
            misheard: &[],
            replaced: &[],
            earlier: &[],
            parts: &parts,
            last_text: &[],
            pieces: &two_pieces(),
            instruction: None,
        },
        Answering::Entries,
    );
    let start = message.find(" name=\"context\"").expect("the section");
    let start = message[..start].rfind("<section ").expect("its start");
    message[start..].to_string()
}

/// `message`, the request of a dictation without pieces and without a
/// spoken instruction, as it is with the two: their section right after
/// the text's.
fn with_the_pieces(message: &str, settings: &AppSettings) -> String {
    let text = message.find(" name=\"text\"").expect("the text");
    let at = message[text..].find("</section>").expect("its end") + text + "</section>".len();
    format!(
        "{}\n\n{}{}",
        &message[..at],
        context_section(settings),
        &message[at..]
    )
}

/// The request the fixed form makes with `settings`' prompts of `text`,
/// `said`, `earlier` dictations and `pieces`, as [`messages_of`] gives
/// it: in one message, or with a system part where the provider takes a
/// schema.
fn form_of(
    settings: &AppSettings,
    text: &str,
    said: Option<&str>,
    earlier: &[String],
    pieces: &[ContextPiece],
) -> String {
    use danywhere_core::llm_request::{self, Answering, Contents, Part, PartKind};
    let prompts: Vec<String> = danywhere_core::prompt_library::requested(settings)
        .iter()
        .map(|prompt| prompt.prompt.clone())
        .collect();
    let terms = danywhere_core::word_lists::merged_vocabulary(settings);
    let spoken = [Part {
        kind: PartKind::Spoken,
        text,
    }];
    let contents = Contents {
        id: llm_request::id_of(settings),
        prompts: &prompts,
        terms: &terms,
        misheard: &[],
        replaced: &[],
        earlier,
        parts: if text.is_empty() { &[] } else { &spoken },
        last_text: &[],
        pieces,
        instruction: said,
    };
    let structured = settings
        .active_post_process_provider()
        .is_some_and(|provider| provider.supports_structured_output);
    if structured {
        let (system, user) = llm_request::build(&contents, Answering::Entries);
        format!("[system]\n{system}\n[user]\n{user}")
    } else {
        format!(
            "[user]\n{}",
            llm_request::one_message(&contents, Answering::Text)
        )
    }
}

/// Dictates "the first one" in the notes window, ending with the start
/// shortcut (no post-processing), then "hello" there ended with
/// post-processing, both with `settings` and taking their pieces from
/// `collected`. Returns the ports and the request's messages.
fn two_dictations(settings: AppSettings, collected: &dyn CollectedPieces) -> (FakePorts, String) {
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
    let first = taking(
        settings.clone(),
        EndChoice::Start(FACTORY_START_ID.to_string()),
        collected,
    );
    assert!(!first.post_process);
    finish(&ports, first);
    ports.take_events();
    ports.set_script(Script {
        window: Some(notes_window().into()),
        ..Script::default()
    });
    finish(&ports, taking(settings, post_processing(), collected));
    let request = requests.recv_timeout(LONG).expect("a request");
    assert!(requests.try_recv().is_err(), "one request only");
    (ports, messages_of(&request))
}

/// The pieces History keeps with entry `id`.
fn kept(ports: &FakePorts, id: i64) -> Vec<ContextPiece> {
    ports.history().entry_pieces(id).expect("readable")
}

#[test]
fn each_end_says_on_its_own_whether_earlier_dictations_and_the_collected_context_go_along() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_in(dir.path());
    for send_context in [false, true] {
        let settings =
            |send_collected| with_boxes(post_process_settings(""), send_context, send_collected);
        // Without the box, with pieces there: today's request.
        let (ports, without) = two_dictations(settings(false), &collection);
        assert_eq!(without.contains("the first one"), send_context, "{without}");
        assert!(!without.contains("collected_context"), "{without}");
        assert!(kept(&ports, 2).is_empty());
        // With the box and an empty collection: the same request.
        let (ports, empty) = two_dictations(settings(true), &NoCollection);
        assert_eq!(empty, without);
        assert!(kept(&ports, 2).is_empty());
        // With the box and the pieces.
        let (ports, with) = two_dictations(settings(true), &collection);
        assert_eq!(
            with,
            with_the_pieces(&without, &settings(true)),
            "send context {send_context}"
        );
        assert_eq!(kept(&ports, 2), two_pieces());
        // The first dictation wasn't post-processed: it keeps none.
        assert!(kept(&ports, 1).is_empty());
    }
    // The collection is as it was.
    assert_eq!(collection.context_pieces(), two_pieces());
}

/// A dictation with the pieces of `collected`, ended as `end` in
/// `settings`; its request's messages, if one went out.
fn one_dictation(
    settings: AppSettings,
    end: EndChoice,
    collected: &dyn CollectedPieces,
) -> (FakePorts, Option<String>) {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let mut settings = settings;
    for provider in settings.post_process_providers.iter_mut() {
        provider.base_url = url.clone();
    }
    let ports = FakePorts::new(Script::default());
    finish(&ports, taking(settings, end, collected));
    let request = requests
        .recv_timeout(Duration::from_millis(500))
        .ok()
        .map(|request| messages_of(&request));
    (ports, request)
}

#[test]
fn a_hold_and_an_instruction_shortcut_say_it_too() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_in(dir.path());
    let base = post_process_settings("");
    let hold = base.hold_keys[0].id.clone();
    let instruction = base.instruction_keys[0].id.clone();
    for end in [
        EndChoice::Held(hold).with_instruction_key(),
        EndChoice::Instruction(instruction),
    ] {
        let (_, without) = one_dictation(
            with_boxes(base.clone(), false, false),
            end.clone(),
            &collection,
        );
        let without = without.expect("a request");
        let (ports, with) = one_dictation(
            with_boxes(base.clone(), false, true),
            end.clone(),
            &collection,
        );
        assert_eq!(
            with.expect("a request"),
            with_the_pieces(&without, &base),
            "{end:?}"
        );
        assert_eq!(kept(&ports, 1), two_pieces(), "{end:?}");
    }
}

#[test]
fn a_dictation_that_is_not_post_processed_sends_nothing_and_keeps_no_pieces() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_in(dir.path());
    // Ended without asking, and in a profile that never post-processes.
    let mut never = post_process_settings("");
    never.post_process_mode = danywhere_core::settings::PostProcessMode::Never;
    for (settings, end) in [
        (
            post_process_settings(""),
            EndChoice::Start(FACTORY_START_ID.to_string()),
        ),
        (never, post_processing()),
    ] {
        let (ports, request) = one_dictation(with_boxes(settings, true, true), end, &collection);
        assert_eq!(request, None);
        assert!(kept(&ports, 1).is_empty());
        assert_eq!(ports.entries()[0].transcription_text, "hello");
    }
    // The same collection with a dictation that post-processes: they go.
    let (ports, request) = one_dictation(
        with_boxes(post_process_settings(""), true, true),
        post_processing(),
        &collection,
    );
    assert!(request.expect("a request").contains(PIECES_BLOCK));
    assert_eq!(kept(&ports, 1), two_pieces());
}

#[test]
fn the_pieces_are_those_of_the_moment_the_recording_ended() {
    let dir = tempfile::tempdir().unwrap();
    let collection = std::sync::Arc::new(collection_in(dir.path()));
    let (url, requests) = llm_server(vec![("200 OK", POLISHED), ("200 OK", POLISHED)]);
    let mut settings = with_boxes(post_process_settings(&url), false, true);
    settings
        .post_process_providers
        .iter_mut()
        .for_each(|p| p.base_url = url.clone());

    // The same dictation without a change, for the request it makes.
    let ports = FakePorts::new(Script::default());
    finish(
        &ports,
        taking(settings.clone(), post_processing(), collection.as_ref()),
    );
    let unchanged = messages_of(&requests.recv_timeout(LONG).expect("a request"));

    // Now with the recognition held back: a piece is added and one removed
    // while the text is computed.
    let gate = Gate::default();
    let ports = FakePorts::new(Script {
        hold_transcription: Some(gate.clone()),
        ..Script::default()
    });
    let snapshot = taking(settings, post_processing(), collection.as_ref());
    let running = {
        let ports = ports.clone();
        std::thread::spawn(move || finish(&ports, snapshot))
    };
    assert!(ports.wait_for(
        &Event::Transcribe {
            samples: SAMPLES,
            load_end_model: false
        },
        LONG
    ));
    collection
        .add(
            NewPiece {
                text: ADDED_LATER.to_string(),
                app_name: Some("Notizen".to_string()),
                ..NewPiece::default()
            },
            1_795_300_009_000,
        )
        .expect("added");
    let first_id = collection.pieces()[0].id.clone();
    collection.remove(&first_id).expect("removed");
    gate.open();
    running.join().expect("finished");
    let changed = messages_of(&requests.recv_timeout(LONG).expect("a request"));
    assert_eq!(changed, unchanged);
    assert!(!changed.contains(ADDED_LATER));
    assert_eq!(kept(&ports, 1), two_pieces());
    // The collection has what was done meanwhile.
    assert_eq!(
        collection
            .context_pieces()
            .iter()
            .map(|piece| piece.text.as_str())
            .collect::<Vec<_>>(),
        [SECOND, ADDED_LATER]
    );
}

/// A server with a session that refuses the job: it doesn't know the
/// requirement the pieces bring.
fn server_without_the_requirement() -> danywhere_core::post_process_place::testing::FakeServer {
    let server = server_with_a_session();
    server.answers(Err(
        danywhere_core::post_process_place::ServerJobError::Refused(
            danywhere_core::server_protocol::ErrorCode::UnmetRequirement,
        ),
    ));
    server
}

#[test]
fn a_server_that_does_not_know_the_pieces_leaves_the_dictated_text_and_keeps_none() {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_in(dir.path());
    let settings = with_boxes(server_model_settings(&url), false, true);
    let snapshot = taking(settings, post_processing(), &collection);
    let values = snapshot.values.clone();
    let append_text = snapshot.end.append_text.clone();
    let server = server_without_the_requirement();
    let ports = FakePorts::new(Script {
        server_session: Some(server.clone()),
        ..Script::default()
    });
    finish(&ports, snapshot);

    // The job carried the pieces, and requires them of the server.
    let ran = server.ran();
    assert_eq!(ran.len(), 1);
    let job = &ran[0].1;
    assert_eq!(
        job.context.as_ref().map(|context| context.pieces.clone()),
        Some(two_pieces())
    );
    assert!(danywhere_core::server_protocol::required_by(job)
        .contains(&danywhere_core::server_protocol::COLLECTED_CONTEXT.to_string()));
    // As a server that didn't post-process: the text as dictated, its one
    // notice, and nothing to the profile's provider.
    let events = ports.take_events();
    assert_eq!(
        after(&events, &Event::SpawnPaste),
        vec![
            Event::RedoLookedAt(1),
            paste("hello", &values, &append_text),
            Event::ClearNotice,
            Event::SoundAfterDictation(pasted_end()),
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
    assert!(kept(&ports, 1).is_empty());
}

#[test]
fn the_way_back_from_the_server_takes_the_pieces_to_the_profile_s_provider() {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_in(dir.path());
    let mut settings = with_boxes(server_model_settings(&url), false, true);
    settings.server_post_processing_fallback =
        danywhere_core::post_process_place::ServerFallback::ProfileProvider;
    let ports = FakePorts::new(Script {
        server_session: Some(server_without_the_requirement()),
        ..Script::default()
    });
    finish(
        &ports,
        taking(settings.clone(), post_processing(), &collection),
    );
    let message = messages_of(&requests.recv_timeout(LONG).expect("a request"));
    assert!(message.contains(PIECES_BLOCK), "{message}");
    assert!(message.contains(&context_section(&settings)), "{message}");
    assert_eq!(kept(&ports, 1), two_pieces());
    assert_eq!(
        ports.entries()[0].post_processed_text.as_deref(),
        Some("polished")
    );
}

/// A collection whose reading fails.
struct Unreadable;

impl CollectedPieces for Unreadable {
    fn context_pieces(&self) -> Result<Vec<ContextPiece>, String> {
        Err("the collection's lock was poisoned".to_string())
    }

    fn tally(&self) -> Result<danywhere_core::context_collection::Tally, String> {
        Err("the collection's lock was poisoned".to_string())
    }
}

#[test]
fn a_collection_that_cannot_be_opened_or_read_leaves_the_dictation_as_without_pieces() {
    // A folder in the file's place: the file can't be read, so nothing
    // is written in this run and the collection is empty.
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join(danywhere_storage::context_file::FILE_NAME)).unwrap();
    let (blocked, opened) = danywhere_storage::context_file::open(dir.path());
    assert!(
        matches!(
            opened,
            danywhere_core::context_collection::Opened::Blocked { .. }
        ),
        "{opened:?}"
    );
    let settings = with_boxes(post_process_settings(""), true, true);
    let (_, plain) = one_dictation(settings.clone(), post_processing(), &NoCollection);
    let plain = plain.expect("a request");
    // A collection that can be read sends its pieces.
    let readable = tempfile::tempdir().unwrap();
    let (_, sent) = one_dictation(
        settings.clone(),
        post_processing(),
        &collection_in(readable.path()),
    );
    assert_eq!(sent.expect("a request"), with_the_pieces(&plain, &settings));
    for collected in [&blocked as &dyn CollectedPieces, &Unreadable] {
        let (ports, request) = one_dictation(settings.clone(), post_processing(), collected);
        assert_eq!(request.as_deref(), Some(plain.as_str()));
        assert!(kept(&ports, 1).is_empty());
        let events = ports.take_events();
        assert!(
            events
                .iter()
                .any(|event| matches!(event, Event::Paste { text, .. } if text == "polished")),
            "{events:?}"
        );
    }
}

// ---- An instruction alone --------------------------------------------------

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

/// Nothing dictated, then "fasse das zusammen" spoken after the
/// instruction key, ended as `snapshot` says. Returns the request's
/// messages.
fn instruction_alone(
    ports: &FakePorts,
    requests: &std::sync::mpsc::Receiver<serde_json::Value>,
    snapshot: DictationSnapshot,
) -> String {
    instruction_alone_ended(ports, snapshot);
    messages_of(&requests.recv_timeout(LONG).expect("a request"))
}

/// [`instruction_alone`] up to its end, whoever post-processes it.
fn instruction_alone_ended(ports: &FakePorts, snapshot: DictationSnapshot) {
    let slot = slot();
    assert!(begin(
        ports,
        slot,
        Cut {
            session: 1,
            binding_id: START,
            key_id: "instruction_1795300000001",
            settings: AppSettings::default(),
            use_streaming_overlay: false,
            sends_context: false,
            // Every shortcut of the test has the same boxes (`with_boxes`).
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
    stopped(&snapshot, ports);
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
}

#[test]
fn an_instruction_alone_carries_the_pieces_as_what_its_command_works_on() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_in(dir.path());
    let script = || Script {
        split: Some(tone(0)),
        recording: Some(tone(8_000)),
        transcription: Ok(String::new()),
        instruction: Ok("fasse das zusammen".to_string()),
        ..Script::default()
    };
    let (url, requests) = llm_server(vec![("200 OK", POLISHED), ("200 OK", POLISHED)]);
    let ended = |send_collected| {
        let settings = with_boxes(post_process_settings(&url), false, send_collected);
        taking(settings, EndChoice::Key(PLAIN.to_string()), &collection)
    };
    let ports = FakePorts::new(script());
    let without = instruction_alone(&ports, &requests, ended(false));
    assert!(without.contains("fasse das zusammen"), "{without}");
    let settings = with_boxes(post_process_settings(&url), false, true);
    assert_eq!(
        without,
        form_of(&settings, "", Some("fasse das zusammen"), &[], &[])
    );
    assert!(
        without.contains("Carry out this command on its own."),
        "{without}"
    );
    let ports = FakePorts::new(script());
    let with = instruction_alone(&ports, &requests, ended(true));
    // The command works on the pieces now.
    assert_eq!(
        with,
        form_of(
            &settings,
            "",
            Some("fasse das zusammen"),
            &[],
            &two_pieces()
        )
    );
    assert!(
        with.contains("Carry out this command on the context"),
        "{with}"
    );
    assert_eq!(kept(&ports, 1), two_pieces());
    // The pill: plain from the cut on, and what the end took.
    assert_eq!(
        ports.collected_told(),
        vec![
            (1, true, None),
            (1, true, Some(context_only(collection.tally())))
        ]
    );
}

/// What a dictation pasted, in its order.
fn pasted(ports: &FakePorts) -> Vec<String> {
    ports
        .take_events()
        .into_iter()
        .filter_map(|event| match event {
            Event::Paste { text, .. } => Some(text),
            _ => None,
        })
        .collect()
}

/// A model that answers the list with `text` and keeps what it was asked:
/// whoever holds the server's own model, as the server asks it.
struct ServersModel {
    text: &'static str,
    asked: std::sync::Mutex<Vec<(String, String)>>,
}

impl danywhere_llm::flow::Model for ServersModel {
    fn provider_id(&self) -> &str {
        danywhere_core::settings::LOCAL_MODEL_PROVIDER_ID
    }

    fn structured(&self) -> bool {
        true
    }

    async fn ask_structured(
        &self,
        system: String,
        user: String,
        _schema: serde_json::Value,
        _answer_limit: Option<u64>,
    ) -> Result<danywhere_llm::flow::Answer, danywhere_llm::flow::AskError> {
        self.asked.lock().unwrap().push((system, user));
        Ok(danywhere_llm::flow::Answer {
            content: Some(serde_json::json!({ "parts": [self.text] }).to_string()),
            effort_ignored: false,
            form: danywhere_llm::flow::AnswerForm::Json,
        })
    }

    async fn ask(
        &self,
        _message: String,
        _answer_limit: Option<u64>,
    ) -> Result<danywhere_llm::flow::Answer, danywhere_llm::flow::AskError> {
        unreachable!("the schema is taken")
    }
}

// "Translate that" without a dictation works on the pieces: from the
// instruction key to the inserted text, over a provider and over a
// DanyWhere server, whose own model gets the request the same code
// builds from the job (`llm_request`). The local model asks as a provider
// on this computer does (`local_llm::tests::memory`).
#[test]
fn an_instruction_alone_with_pieces_goes_from_the_key_to_the_inserted_text_on_every_way() {
    const SAID: &str = "fasse das zusammen";
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_in(dir.path());
    let script = || Script {
        split: Some(tone(0)),
        recording: Some(tone(8_000)),
        transcription: Ok(String::new()),
        instruction: Ok(SAID.to_string()),
        ..Script::default()
    };

    // A provider, asked from this computer: its answer goes in.
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let settings = with_boxes(post_process_settings(&url), false, true);
    let ports = FakePorts::new(script());
    let sent = instruction_alone(
        &ports,
        &requests,
        taking(
            settings.clone(),
            EndChoice::Key(PLAIN.to_string()),
            &collection,
        ),
    );
    assert_eq!(sent, form_of(&settings, "", Some(SAID), &[], &two_pieces()));
    assert_eq!(pasted(&ports), vec!["polished".to_string()]);
    assert_eq!(kept(&ports, 1), two_pieces());

    // A DanyWhere server's own model: the job carries the instruction and
    // the pieces, the server's text goes in.
    let settings = with_boxes(server_model_settings(&no_server()), false, true);
    let server = server_with_a_session();
    server.answers(Ok(danywhere_core::post_process_job::JobDone {
        text: "Kraniche am Moor, zurück mit der Kleinbahn.".to_string(),
        ..Default::default()
    }));
    let ports = FakePorts::new(Script {
        server_session: Some(server.clone()),
        ..script()
    });
    instruction_alone_ended(
        &ports,
        taking(
            settings.clone(),
            EndChoice::Key(PLAIN.to_string()),
            &collection,
        ),
    );
    assert_eq!(
        pasted(&ports),
        vec!["Kraniche am Moor, zurück mit der Kleinbahn.".to_string()]
    );
    let ran = server.ran();
    assert_eq!(ran.len(), 1);
    let job = ran[0].1.clone();
    assert_eq!(job.text, "");
    assert_eq!(job.instruction.as_deref(), Some(SAID));
    assert_eq!(
        job.context.as_ref().map(|context| context.pieces.clone()),
        Some(two_pieces())
    );
    assert_eq!(
        job.request_id.as_deref(),
        Some(danywhere_core::llm_request::id_of(&settings))
    );
    // What the server's model gets of that job is the request this
    // computer makes, with the schema; its answer is the text.
    let model = ServersModel {
        text: "Kraniche am Moor.",
        asked: std::sync::Mutex::new(Vec::new()),
    };
    let outcome = danywhere_core::runtime::block_on(danywhere_llm::flow::run_job(&job, &model));
    let danywhere_llm::flow::Outcome::Done(done) = outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(done.text, "Kraniche am Moor.");
    let asked = model.asked.lock().unwrap().clone();
    let mut structured = settings.clone();
    for provider in structured.post_process_providers.iter_mut() {
        provider.supports_structured_output = true;
    }
    assert_eq!(
        format!("[system]\n{}\n[user]\n{}", asked[0].0, asked[0].1),
        form_of(&structured, "", Some(SAID), &[], &two_pieces())
    );
    assert!(
        asked[0].0.contains("Carry out this command on the context"),
        "{}",
        asked[0].0
    );
}

// ---- The pill ---------------------------------------------------------------

/// What the pill keeps of a collection without text pieces.
fn context_only(
    tally: danywhere_core::context_collection::Tally,
) -> danywhere_core::context_collection::Tallies {
    danywhere_core::context_collection::Tallies {
        text: Default::default(),
        context: tally,
    }
}

#[test]
fn the_pill_keeps_what_each_dictation_took_and_whether_it_goes_along() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_in(dir.path());
    let taken = context_only(collection.tally());
    assert_eq!(taken.context.pieces, 2);
    for send_collected in [false, true] {
        let settings = with_boxes(post_process_settings(""), true, send_collected);
        let (ports, _) = two_dictations(settings, &collection);
        // The first isn't post-processed: crossed out; the second as its
        // end's box says.
        assert_eq!(
            ports.collected_told(),
            vec![(1, false, Some(taken)), (1, send_collected, Some(taken))],
            "collected {send_collected}"
        );
    }
}

#[test]
fn a_collection_that_cannot_be_counted_leaves_the_pill_empty_and_the_dictation_goes_on() {
    let settings = with_boxes(post_process_settings(""), false, true);
    let (ports, request) = two_dictations(settings, &Unreadable);
    assert!(request.contains("hello"), "{request}");
    let nothing = danywhere_core::context_collection::Tallies::default();
    assert_eq!(
        ports.collected_told(),
        vec![(1, false, Some(nothing)), (1, true, Some(nothing))]
    );
}

// ---- What the log and the notices hold ------------------------------------

/// Every log line of this test binary that holds a word of [`MARKERS`].
mod marker_log {
    use log::{LevelFilter, Log, Metadata, Record};
    use std::sync::{Mutex, Once, PoisonError};

    static FOUND: Mutex<Vec<String>> = Mutex::new(Vec::new());

    struct Watch;

    impl Log for Watch {
        fn enabled(&self, _: &Metadata) -> bool {
            true
        }

        fn log(&self, record: &Record) {
            let line = format!("{} {}", record.target(), record.args());
            if super::MARKERS.iter().any(|marker| line.contains(marker)) {
                FOUND
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(line);
            }
        }

        fn flush(&self) {}
    }

    static WATCH: Watch = Watch;

    /// Watches the log of every thread from now on, at every level;
    /// whether this test binary's logger is the watch.
    pub fn start() -> bool {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| {
            if log::set_logger(&WATCH).is_ok() {
                log::set_max_level(LevelFilter::Trace);
            }
        });
        log::max_level() == LevelFilter::Trace
    }

    pub fn found() -> Vec<String> {
        FOUND.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

#[test]
fn no_log_line_and_no_notice_holds_a_word_of_a_piece() {
    assert!(marker_log::start(), "the log is watched");
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_in(dir.path());
    // Sent, refused by a server, and failed at the provider.
    let (ports, sent) = two_dictations(
        with_boxes(post_process_settings(""), true, true),
        &collection,
    );
    assert!(sent.contains(PIECES_BLOCK), "{sent}");
    let mut events = ports.take_events();
    let ports = FakePorts::new(Script {
        server_session: Some(server_without_the_requirement()),
        ..Script::default()
    });
    finish(
        &ports,
        taking(
            with_boxes(server_model_settings(&no_server()), true, true),
            post_processing(),
            &collection,
        ),
    );
    events.extend(ports.take_events());
    let ports = FakePorts::new(Script::default());
    finish(
        &ports,
        taking(
            with_boxes(post_process_settings(&no_server()), true, true),
            post_processing(),
            &collection,
        ),
    );
    events.extend(ports.take_events());
    assert!(events.iter().any(|event| matches!(event, Event::Raise(_))));
    for event in &events {
        if let Event::Raise(notice) = event {
            let shown = format!("{notice:?}");
            assert!(
                !MARKERS.iter().any(|marker| shown.contains(marker)),
                "{shown}"
            );
        }
    }
    assert_eq!(marker_log::found(), Vec::<String>::new());
}

// ---- Waiting ----------------------------------------------------------------

/// The fastest of `runs` dictations ended with post-processing, from the
/// end of the recording to the request reaching the provider.
fn fastest_to_the_request(collected: &dyn CollectedPieces, runs: usize) -> Duration {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED); 16]);
    let settings = with_boxes(post_process_settings(&url), true, true);
    (0..runs)
        .map(|_| {
            let ports = FakePorts::new(Script::default());
            let started = Instant::now();
            let snapshot = taking(settings.clone(), post_processing(), collected);
            finish(&ports, snapshot);
            let message = messages_of(&requests.recv_timeout(LONG).expect("a request"));
            let elapsed = started.elapsed();
            let pieces = collected.context_pieces().expect("readable");
            assert_eq!(
                message.contains(" name=\"context\""),
                !pieces.is_empty(),
                "{message}"
            );
            elapsed
        })
        .min()
        .expect("runs")
}

#[test]
fn three_pieces_dont_hold_up_the_end_of_a_dictation() {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_in(dir.path());
    collection
        .add(
            NewPiece {
                text: "Wanderkarte Moorweg, Abschnitt drei ".repeat(200),
                ..NewPiece::default()
            },
            1_795_300_001_000,
        )
        .expect("added");
    assert_eq!(collection.context_pieces().len(), 3);
    let without = fastest_to_the_request(&NoCollection, 7);
    let with = fastest_to_the_request(&collection, 7);
    println!("to the request: without pieces {without:?}, with three {with:?}");
    // Some 3 ms more on an idle machine. A busy one spreads the two by more
    // than that, so this only catches work of another order, such as reading
    // the file for each piece.
    assert!(
        with <= without * 3 + Duration::from_millis(50),
        "without {without:?}, with {with:?}"
    );
}

/// A provider that answers [`POLISHED`] to one request only once the test
/// lets it: the request's body comes at once, the answer when `release`
/// gets a word. Returns its URL, the body and the release.
fn held_llm_server() -> (
    String,
    std::sync::mpsc::Receiver<serde_json::Value>,
    std::sync::mpsc::Sender<()>,
) {
    use std::io::{Read, Write};

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let (bodies, body) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = Vec::new();
        let mut buffer = [0; 8192];
        loop {
            let n = stream.read(&mut buffer).unwrap_or(0);
            if n == 0 {
                break;
            }
            request.extend_from_slice(&buffer[..n]);
            let text = String::from_utf8_lossy(&request).to_string();
            let Some(end) = text.find("\r\n\r\n") else {
                continue;
            };
            let length = text[..end]
                .lines()
                .find_map(|line| {
                    line.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .and_then(|n| n.trim().parse::<usize>().ok())
                })
                .unwrap_or(0);
            if request.len() >= end + 4 + length {
                let _ = bodies.send(serde_json::from_str(&text[end + 4..]).unwrap_or_default());
                break;
            }
        }
        let _ = released.recv_timeout(LONG);
        let response = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{POLISHED}",
            POLISHED.len()
        );
        let _ = stream.write_all(response.as_bytes());
    });
    (format!("http://{address}"), body, release)
}

/// The app's side of the collected context's shortcuts, made up: the
/// collection of a test, a selection that holds `selected`'s next text,
/// and an overlay a dictation has.
struct PressingHost {
    collection: std::sync::Arc<ContextCollection>,
    selected: std::sync::Mutex<Vec<&'static str>>,
    notices: std::sync::Mutex<usize>,
}

impl danywhere_core::events::EventSink for PressingHost {
    fn send(&self, _event: danywhere_core::events::CoreEvent) {}
}

impl danywhere_core::context_keys::ContextKeyHost for PressingHost {
    fn collection(&self) -> Option<std::sync::Arc<ContextCollection>> {
        Some(self.collection.clone())
    }

    fn read_selection(
        &self,
        _waiting: &dyn Fn(),
    ) -> danywhere_core::selection_request::SelectionAnswer {
        let text = self.selected.lock().unwrap().remove(0);
        danywhere_core::selection_request::SelectionAnswer::Text(NewPiece {
            text: text.to_string(),
            app_name: Some("Notizen".to_string()),
            ..NewPiece::default()
        })
    }

    fn now_ms(&self) -> i64 {
        1_795_300_010_000
    }

    fn events(&self) -> &dyn danywhere_core::events::EventSink {
        self
    }

    fn overlay_busy(&self) -> bool {
        true
    }

    fn show_collected_notice(
        &self,
        _notice: &danywhere_core::context_keys::CollectedNotice,
        _duration: Duration,
    ) {
        *self.notices.lock().unwrap() += 1;
    }
}

/// What a dictation did, for comparing two: its events, the request's
/// messages, its entry's texts and the pieces History kept.
fn dictation_with_presses(
    collection: std::sync::Arc<ContextCollection>,
    press_while: &dyn Fn(&str),
) -> (
    Vec<Event>,
    String,
    (String, Option<String>),
    Vec<ContextPiece>,
) {
    let (url, body, release) = held_llm_server();
    let settings = with_boxes(post_process_settings(&url), false, true);
    let gate = Gate::default();
    let ports = FakePorts::new(Script {
        hold_transcription: Some(gate.clone()),
        window: Some(notes_window().into()),
        ..Script::default()
    });
    press_while("recording");
    let snapshot = taking(settings, post_processing(), collection.as_ref());
    let running = {
        let ports = ports.clone();
        std::thread::spawn(move || finish(&ports, snapshot))
    };
    assert!(ports.wait_for(
        &Event::Transcribe {
            samples: SAMPLES,
            load_end_model: false
        },
        LONG
    ));
    press_while("transcribing");
    gate.open();
    let request = body.recv_timeout(LONG).expect("a request");
    press_while("post-processing");
    release.send(()).expect("the provider waits");
    running.join().expect("finished");
    let entry = ports.entries().pop().expect("an entry");
    // The provider's address is each run's own.
    let events = ports
        .take_events()
        .into_iter()
        .map(|event| match event {
            Event::Paste {
                text,
                values: Some(mut values),
                append_text,
            } => {
                values
                    .post_process_providers
                    .iter_mut()
                    .for_each(|provider| provider.base_url.clear());
                Event::Paste {
                    text,
                    values: Some(values),
                    append_text,
                }
            }
            other => other,
        })
        .collect();
    (
        events,
        messages_of(&request),
        (entry.transcription_text, entry.post_processed_text),
        kept(&ports, entry.id),
    )
}

#[test]
fn pressing_the_shortcuts_during_a_dictation_leaves_it_as_it_was() {
    use danywhere_core::context_keys::{press::press, ContextKey};

    // The same dictation without a press, with the pieces a press during
    // its recording would have added.
    let dir = tempfile::tempdir().unwrap();
    let quiet = std::sync::Arc::new(collection_in(dir.path()));
    quiet
        .add(
            NewPiece {
                text: ADDED_LATER.to_string(),
                app_name: Some("Notizen".to_string()),
                ..NewPiece::default()
            },
            1_795_300_010_000,
        )
        .expect("added");
    let without = dictation_with_presses(quiet, &|_| {});

    // Now with a press in each phase: one that adds while it records, then
    // adding and removing while it transcribes and post-processes.
    let dir = tempfile::tempdir().unwrap();
    let collection = std::sync::Arc::new(collection_in(dir.path()));
    let host = PressingHost {
        collection: collection.clone(),
        selected: std::sync::Mutex::new(vec![ADDED_LATER, "Fernglas einpacken", "Thermoskanne"]),
        notices: std::sync::Mutex::new(0),
    };
    let with = dictation_with_presses(collection.clone(), &|phase| match phase {
        "recording" => {
            press(ContextKey::Add, &host);
        }
        "transcribing" => {
            press(ContextKey::Add, &host);
            press(ContextKey::RemoveNewest, &host);
            press(ContextKey::RemoveNewest, &host);
        }
        _ => {
            press(ContextKey::Add, &host);
            press(ContextKey::RemoveAll, &host);
        }
    });

    assert_eq!(with.1, without.1, "the request");
    assert!(
        with.1.contains(ADDED_LATER),
        "the piece of its recording went"
    );
    assert!(!with.1.contains("Fernglas") && !with.1.contains("Thermoskanne"));
    assert_eq!(with.0, without.0, "what the dictation did");
    assert_eq!(with.2, without.2, "the entry's texts");
    assert_eq!(with.3, without.3, "the pieces History kept");
    assert_eq!(with.3.len(), 3);
    // The presses did what they do, and the overlay stayed the dictation's.
    assert!(collection.pieces().is_empty());
    assert_eq!(*host.notices.lock().unwrap(), 0);
}
