//! DanyWhere: a dictation's text in parts, as a whole, from the collection
//! to the inserted text: what was spoken and each text piece go to the
//! language model each by itself and come back each by itself, on every
//! way (a provider with and without a schema, a DanyWhere server that
//! knows the parts and one that doesn't); an answer that could have lost a
//! part puts in what was spoken alone, with its notice, and keeps the
//! pieces. Fakes as in the other flow tests, real History, a real
//! collection in a folder of its own, and real post-processing against a
//! local server.

use super::*;
use danywhere_core::context_collection::{Outcome, Role};
use danywhere_core::llm_request::{self, Answering, Contents, Part, PartKind};
use std::sync::Arc;

const LONG: Duration = Duration::from_secs(10);

/// A passage selected in Mail and added to the text before the recording.
const BEFORE: &str = "Können wir das Treffen auf Donnerstag um zehn verschieben?";
/// What was spoken.
const SPOKEN: &str = "bei mir geht das. sag bitte auch den anderen bescheid.";
/// A passage added to the text while the recording ran.
const DURING: &str = "Gruß, Tom";

/// The three pieces: one before the recording, one during it, and what was
/// spoken between them.
fn three_parts() -> Vec<(&'static str, Role, i64)> {
    vec![
        (BEFORE, Role::Text, BEGAN - 5_000),
        (DURING, Role::Text, BEGAN + 1_000),
    ]
}

/// The parts of [`three_parts`] as the request carries them.
fn request_parts() -> [Part<'static>; 3] {
    [
        Part {
            kind: PartKind::Selected { app: Some("Mail") },
            text: BEFORE,
        },
        Part {
            kind: PartKind::Spoken,
            text: SPOKEN,
        },
        Part {
            kind: PartKind::Selected { app: Some("Mail") },
            text: DURING,
        },
    ]
}

/// The provider's answer whose content is `content`.
fn reply(content: &str) -> String {
    serde_json::json!({ "choices": [{ "message": { "content": content } }] }).to_string()
}

/// The provider's answer with `entries` as the list.
fn listed(entries: &[&str]) -> String {
    reply(&serde_json::json!({ "parts": entries }).to_string())
}

/// `settings` whose provider takes the answer's schema.
fn structured(mut settings: AppSettings) -> AppSettings {
    for provider in settings.post_process_providers.iter_mut() {
        provider.supports_structured_output = true;
    }
    settings
}

/// The request the fixed form makes with `settings` of the three parts,
/// as [`messages_of`] gives it.
fn form_of(settings: &AppSettings) -> String {
    let prompts: Vec<String> = danywhere_core::prompt_library::requested(settings)
        .iter()
        .map(|prompt| prompt.prompt.clone())
        .collect();
    let terms = danywhere_core::word_lists::merged_vocabulary(settings);
    let parts = request_parts();
    let contents = Contents {
        id: llm_request::id_of(settings),
        prompts: &prompts,
        terms: &terms,
        misheard: &[],
        replaced: &[],
        earlier: &[],
        parts: &parts,
        pieces: &[],
        instruction: None,
    };
    let schema_taken = settings
        .active_post_process_provider()
        .is_some_and(|provider| provider.supports_structured_output);
    if schema_taken {
        let (system, user) = llm_request::build(&contents, Answering::Entries);
        format!("[system]\n{system}\n[user]\n{user}")
    } else {
        format!(
            "[user]\n{}",
            llm_request::one_message(&contents, Answering::Text)
        )
    }
}

/// A dictation of [`SPOKEN`] with the three parts, ended with
/// post-processing at a provider with `settings` that answers `replies` in
/// turn: the ports, the collection and the requests that went out.
fn dictation(
    settings: AppSettings,
    replies: Vec<String>,
) -> (
    FakePorts,
    Arc<danywhere_core::context_collection::ContextCollection>,
    Vec<serde_json::Value>,
) {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &three_parts());
    let replies: Vec<(&'static str, &'static str)> = replies
        .into_iter()
        .map(|reply| ("200 OK", &*Box::leak(reply.into_boxed_str())))
        .collect();
    let count = replies.len();
    let (url, requests) = llm_server(replies);
    let ports = FakePorts::new(Script {
        transcription: Ok(SPOKEN.to_string()),
        ..Script::default()
    })
    .with_collection(collection.clone());
    finish(
        &ports,
        taking(at(&url, settings), post_processing(), collection.as_ref()),
    );
    let mut sent = Vec::new();
    for _ in 0..count {
        match requests.recv_timeout(Duration::from_millis(500)) {
            Ok(request) => sent.push(request),
            Err(_) => break,
        }
    }
    drop(dir);
    (ports, collection, sent)
}

#[test]
fn each_part_goes_to_a_provider_by_itself_and_comes_back_by_itself() {
    let settings = structured(post_process_settings(""));
    let (ports, collection, sent) = dictation(
        settings.clone(),
        vec![listed(&[
            "Können wir das Treffen auf Donnerstag um zehn verschieben?",
            "Bei mir geht das. Sag bitte auch den anderen Bescheid.",
            "Gruß, Tom",
        ])],
    );
    assert_eq!(sent.len(), 1);
    let request = &sent[0];
    let mut expected_settings = settings.clone();
    for provider in expected_settings.post_process_providers.iter_mut() {
        provider.base_url = String::new();
    }
    assert_eq!(messages_of(request), form_of(&expected_settings));
    let schema = &request["response_format"]["json_schema"]["schema"];
    assert_eq!(schema["properties"]["parts"]["minItems"], 3, "{request}");
    assert_eq!(schema["properties"]["parts"]["maxItems"], 3, "{request}");
    let events = ports.take_events();
    assert_eq!(
        pasted(&events),
        ["Können wir das Treffen auf Donnerstag um zehn verschieben?\n\nBei mir geht das. Sag bitte auch den anderen Bescheid.\n\nGruß, Tom"]
    );
    assert!(raised(&events).is_empty(), "{:?}", raised(&events));
    assert!(left(&collection, Role::Text).is_empty());
    assert_eq!(ports.pieces_over(), [Outcome::Inserted]);
    // History's "Show what was sent" has the request with its parts.
    let entry = &ports.entries()[0];
    assert_eq!(entry.transcription_text, SPOKEN);
    let step = entry
        .versions
        .last()
        .and_then(|version| version.steps.last())
        .expect("an AI step");
    let kept = serde_json::to_string(&step.request).expect("JSON");
    assert!(
        kept.contains(r#"<part number=\"1\" kind=\"selected\" from=\"Mail\">"#)
            && kept.contains(r#"<part number=\"2\" kind=\"spoken\">"#)
            && kept.contains(r#"<part number=\"3\" kind=\"selected\" from=\"Mail\">"#),
        "{kept}"
    );
}

#[test]
fn a_provider_without_a_schema_gets_the_parts_in_its_one_message() {
    let settings = post_process_settings("");
    let whole = "Können wir das Treffen auf Donnerstag um zehn verschieben?\n\nBei mir geht das.\n\nGruß, Tom";
    let (ports, _, sent) = dictation(settings.clone(), vec![reply(whole)]);
    assert_eq!(sent.len(), 1);
    assert_eq!(messages_of(&sent[0]), form_of(&settings));
    assert!(messages_of(&sent[0]).contains(
        "Return all parts as one text, in their order, with an empty line between two parts."
    ));
    assert_eq!(pasted(&ports.take_events()), [whole]);
}

#[test]
fn an_answer_that_could_have_lost_a_part_puts_in_what_was_spoken_and_keeps_the_pieces() {
    for (name, entries) in [
        ("an empty list", vec![]),
        ("two entries for three parts", vec!["A.", "B."]),
        ("four entries for three parts", vec!["A.", "B.", "C.", "D."]),
        ("an empty entry", vec!["A.", "", "C."]),
        ("two equal entries", vec!["A.", "A.", "C."]),
    ] {
        let (ports, collection, sent) = dictation(
            structured(post_process_settings("")),
            vec![listed(&entries)],
        );
        assert_eq!(sent.len(), 1, "{name}");
        let events = ports.take_events();
        assert_eq!(pasted(&events), [SPOKEN], "{name}");
        let notices = raised(&events);
        assert_eq!(notices.len(), 1, "{name}: {notices:?}");
        assert_eq!(notices[0].code, NoticeCode::PostProcessFailed, "{name}");
        let detail: serde_json::Value =
            serde_json::from_str(notices[0].detail.as_deref().expect("a detail")).unwrap();
        assert_eq!(detail["pieces_kept"], "spoken_inserted", "{name}");
        assert_eq!(left(&collection, Role::Text), [BEFORE, DURING], "{name}");
        assert_eq!(
            ports.pieces_over(),
            [Outcome::PostProcessingWithoutResult],
            "{name}"
        );
        // History's entry is what went in: what was spoken, no piece
        // under its parts.
        let entry = &ports.entries()[0];
        assert_eq!(entry.transcription_text, SPOKEN, "{name}");
        assert!(
            ports
                .history()
                .entry_text_pieces(entry.id)
                .unwrap()
                .is_empty(),
            "{name}"
        );
        let shown = danywhere_core::runtime::block_on(ports.history().get_entry_by_id(entry.id))
            .unwrap()
            .expect("the entry");
        assert!(shown.text_parts.is_empty(), "{name}");
    }
}

/// A DanyWhere server with a session that offers its model and knows
/// `knows`.
fn server_knowing(knows: Vec<String>) -> danywhere_core::post_process_place::testing::FakeServer {
    let server = danywhere_core::post_process_place::testing::FakeServer::default();
    server.connected(
        "trooper-frankfurt",
        danywhere_core::server_protocol::PostProcessOffer {
            models: vec![danywhere_core::server_protocol::OfferedLlm {
                id: SERVER_MODEL.to_string(),
            }],
            knows,
            ..Default::default()
        },
    );
    server.answers(Ok(danywhere_core::post_process_job::JobDone {
        text: "vom Server".to_string(),
        ..Default::default()
    }));
    server
}

/// A dictation with the three parts that a DanyWhere `server`
/// post-processes: the job it got.
fn job_at(
    server: &danywhere_core::post_process_place::testing::FakeServer,
) -> danywhere_core::post_process_job::Job {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &three_parts());
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let ports = FakePorts::new(Script {
        transcription: Ok(SPOKEN.to_string()),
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
    assert!(
        requests.recv_timeout(Duration::from_millis(100)).is_err(),
        "nothing goes to the provider"
    );
    assert_eq!(pasted(&ports.take_events()), ["vom Server"]);
    assert!(left(&collection, Role::Text).is_empty());
    let ran = server.ran();
    assert_eq!(ran.len(), 1);
    ran[0].1.clone()
}

#[test]
fn a_danywhere_server_that_knows_the_parts_gets_them_as_parts() {
    let server =
        server_knowing(danywhere_core::server_protocol::PostProcessOffer::known_requirements());
    let job = job_at(&server);
    let joined = format!("{BEFORE}\n\n{SPOKEN}\n\n{DURING}");
    assert_eq!(job.text, joined);
    let parts = job.context.as_ref().map(|context| context.parts.clone());
    assert_eq!(
        parts.as_deref().map(|parts| parts
            .iter()
            .map(|part| part.for_request())
            .collect::<Vec<_>>()),
        Some(request_parts().to_vec())
    );
    assert!(danywhere_core::server_protocol::required_by(&job)
        .contains(&danywhere_core::server_protocol::TEXT_PARTS.to_string()));
    // The server's model gets each part by itself, as this computer sends
    // them, and its entries come back joined.
    let model = PartsModel(std::sync::Mutex::new(Vec::new()));
    let outcome = danywhere_core::runtime::block_on(danywhere_llm::flow::run_job(&job, &model));
    let danywhere_llm::flow::Outcome::Done(done) = outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(done.text, "1\n\n2\n\n3");
    let asked = model.0.lock().unwrap().clone();
    assert!(
        asked[0].contains("<part number=\"2\" kind=\"spoken\">\nbei mir geht das"),
        "{}",
        asked[0]
    );
}

#[test]
fn a_danywhere_server_that_does_not_know_the_parts_gets_the_joined_text_as_before() {
    for knows in [
        Vec::new(),
        vec![
            danywhere_core::server_protocol::OPENROUTER_WAY.to_string(),
            danywhere_core::server_protocol::COLLECTED_CONTEXT.to_string(),
            danywhere_core::server_protocol::NAME_CHECK.to_string(),
        ],
    ] {
        let server = server_knowing(knows.clone());
        let job = job_at(&server);
        assert_eq!(job.text, format!("{BEFORE}\n\n{SPOKEN}\n\n{DURING}"));
        assert!(
            job.context
                .as_ref()
                .is_none_or(|context| context.parts.is_empty()),
            "{knows:?}"
        );
        assert!(
            !danywhere_core::server_protocol::required_by(&job)
                .contains(&danywhere_core::server_protocol::TEXT_PARTS.to_string()),
            "{knows:?}"
        );
    }
}

/// A server's own model that answers one entry per part, numbered, and
/// keeps the message it was asked.
struct PartsModel(std::sync::Mutex<Vec<String>>);

impl danywhere_llm::flow::Model for PartsModel {
    fn provider_id(&self) -> &str {
        danywhere_core::settings::LOCAL_MODEL_PROVIDER_ID
    }

    fn structured(&self) -> bool {
        true
    }

    async fn ask_structured(
        &self,
        _system: String,
        user: String,
        schema: serde_json::Value,
        _answer_limit: Option<u64>,
    ) -> Result<danywhere_llm::flow::Answer, danywhere_llm::flow::AskError> {
        self.0.lock().unwrap().push(user);
        let count = schema["properties"]["parts"]["maxItems"]
            .as_u64()
            .unwrap_or(1);
        let entries: Vec<String> = (1..=count).map(|n| n.to_string()).collect();
        Ok(danywhere_llm::flow::Answer {
            content: Some(serde_json::json!({ "parts": entries }).to_string()),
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

#[test]
fn without_text_pieces_the_request_is_what_it_was() {
    // The request and its schema as the build before parts made them for
    // the same dictation (`without_pieces_request.json`, written by that
    // build's own code), character for character.
    let before: serde_json::Value =
        serde_json::from_str(include_str!("without_pieces_request.json")).expect("the file reads");
    let settings = structured(post_process_settings(""));
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let ports = FakePorts::new(Script {
        transcription: Ok(SPOKEN.to_string()),
        ..Script::default()
    });
    finish(
        &ports,
        snapshot_of(at(&url, settings), None, post_processing()),
    );
    let request = requests.recv_timeout(LONG).expect("a request");
    assert_eq!(messages_of(&request), messages_of(&before), "the messages");
    assert_eq!(request["messages"], before["messages"]);
    assert_eq!(
        request["response_format"]["json_schema"]["schema"],
        before["schema"]
    );
}

#[test]
fn the_names_check_and_its_hints_look_at_what_was_spoken_only() {
    // A piece with words that sound like the word lists' terms, and what
    // was spoken without any.
    const LIKE_A_TERM: &str = "Deniware zeigt das Bild.";
    for check in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let collection = collection_with(dir.path(), &[(LIKE_A_TERM, Role::Text, BEGAN - 5_000)]);
        let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
        let ports = FakePorts::new(Script {
            transcription: Ok("hallo zusammen".to_string()),
            word_list_check: Ok(vec!["Deniware", "Bild"]),
            ..Script::default()
        })
        .with_collection(collection.clone());
        finish(
            &ports,
            taking(
                word_list_settings(&url, check),
                post_processing(),
                collection.as_ref(),
            ),
        );
        let events = ports.take_events();
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, Event::CheckWordList(_))),
            "check {check}: {events:?}"
        );
        let request = messages_of(&requests.recv_timeout(LONG).expect("a request"));
        // The piece goes as a part, its words unmarked.
        assert!(
            request.contains(&format!(
                "<part number=\"1\" kind=\"selected\" from=\"Mail\">\n{LIKE_A_TERM}\n</part>"
            )),
            "{request}"
        );
        assert!(
            !request.contains("(DanyWhere?)"),
            "check {check}: {request}"
        );
        assert!(
            !request.contains("may have been misheard."),
            "check {check}: {request}"
        );
    }
}

#[test]
fn a_piece_in_a_cut_recording_stands_in_the_middle_in_the_request_the_text_and_history() {
    // Pressed at 1.2 s, in the pause after "Ich schicke dir": the
    // recording is cut there, what was spoken is two parts.
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &[("den Vertrag", Role::Text, BEGAN + 1_200)]);
    let answer = listed(&[
        "Ich schicke dir.",
        "den Vertrag",
        "den Brief morgen zurück.",
    ]);
    let (url, requests) = llm_server(vec![("200 OK", &*Box::leak(answer.into_boxed_str()))]);
    let ports = FakePorts::new(Script {
        recording: Some(three_phrases()),
        ear: Some(ear),
        ..Script::default()
    })
    .with_collection(collection.clone());
    finish(
        &ports,
        taking(
            at(&url, structured(post_process_settings(""))),
            post_processing(),
            collection.as_ref(),
        ),
    );
    let request = messages_of(&requests.recv_timeout(LONG).expect("a request"));
    assert!(
        request.contains(
            "<part number=\"1\" kind=\"spoken\">\nIch schicke dir\n</part>\n<part number=\"2\" kind=\"selected\" from=\"Mail\">\nden Vertrag\n</part>\n<part number=\"3\" kind=\"spoken\">\nden Brief morgen zurück.\n</part>"
        ),
        "{request}"
    );
    // The entries joined as the parts that went out are: one sentence,
    // though the model ended the first entry with a full stop.
    let events = ports.take_events();
    assert_eq!(
        pasted(&events),
        ["Ich schicke dir. den Vertrag den Brief morgen zurück."]
    );
    assert!(left(&collection, Role::Text).is_empty());
    // History keeps where the piece stands in the transcript, and shows
    // it between the two spoken parts.
    let entry = &ports.entries()[0];
    assert_eq!(
        entry.transcription_text,
        "Ich schicke dir den Brief morgen zurück."
    );
    let kept = ports.history().entry_text_pieces(entry.id).unwrap();
    let spoken: Vec<String> = kept
        .spoken_parts(&entry.transcription_text)
        .into_iter()
        .map(|part| part.text)
        .collect();
    assert_eq!(spoken, ["Ich schicke dir", "den Brief morgen zurück."]);
    let shown = danywhere_core::runtime::block_on(ports.history().get_entry_by_id(entry.id))
        .unwrap()
        .expect("the entry");
    let shown: Vec<(bool, &str)> = shown
        .text_parts
        .iter()
        .map(|part| (part.spoken, part.text.as_str()))
        .collect();
    assert_eq!(
        shown,
        [
            (true, "Ich schicke dir"),
            (false, "den Vertrag"),
            (true, "den Brief morgen zurück."),
        ]
    );
    // "Post-Process Again" and the redo for the application's profile ask
    // the kept parts with the transcript: the piece stays in the middle.
    let again: Vec<String> = kept
        .parts_with(&entry.transcription_text)
        .into_iter()
        .map(|part| part.text)
        .collect();
    assert_eq!(
        again,
        ["Ich schicke dir", "den Vertrag", "den Brief morgen zurück."]
    );
    assert_eq!(
        kept.text_with(&entry.transcription_text),
        "Ich schicke dir den Vertrag den Brief morgen zurück."
    );
    // A text that isn't the transcript (an older version, one changed by
    // hand) has the piece behind it, as its text does.
    let other = kept.parts_with_in("Ich schicke dir den Brief.", &entry.transcription_text);
    assert_eq!(other.len(), 2);
    assert_eq!(
        danywhere_core::context_collection::join_parts(&other),
        kept.text_with_in("Ich schicke dir den Brief.", &entry.transcription_text)
    );
    drop(dir);
}
