//! DanyWhere: a spoken instruction started at rest, with nothing dictated
//! before it (a workflow's exit at rest that takes A8,
//! `dictation_flow::instruction::begin_from_rest`): the whole recording is
//! the instruction, no text section is transcribed, and it works on the
//! collected text pieces as an instruction alone does after a cut. His
//! case of 2026-12-17: the pieces lie there, he speaks the instruction and
//! ends, the result goes in; the start sound or a noise beside it never
//! counts as a dictation; without an instruction nothing is made up,
//! nothing goes in and the pieces stay.

use super::pause_before_instruction_flow::{section_with_voice, INVENTED};
use super::*;
use danywhere_core::collected_pill::Goes;
use danywhere_core::dictation_flow::instruction::{
    at_the_end, begin_from_rest, goes_from_rest, FromRest,
};
use danywhere_core::sound_type::SoundType;

/// The text pieces and the context both go along, as the factory has it.
const ALONG: Goes = Goes {
    text: true,
    context: true,
};

/// What he says: "turn this into a friendly reply".
const SAID: &str = "mach daraus eine freundliche Antwort";

/// 3 s of recording with more voice than any sound accounts for.
fn spoken() -> Recording {
    section_with_voice(48_000, 120)
}

/// How a test's instruction from rest goes.
struct Rest {
    pieces: Vec<(&'static str, Role, i64)>,
    /// The whole recording.
    said: Recording,
    /// What the model hears in it as an instruction.
    heard: &'static str,
    /// How much of its voice the start sound accounts for.
    start_sound_voice: Option<usize>,
    answer: (&'static str, &'static str),
    change: fn(&mut AppSettings),
    end: EndChoice,
    /// A DanyWhere server that is to post-process with its own model.
    server: Option<danywhere_core::post_process_place::testing::FakeServer>,
}

impl Default for Rest {
    fn default() -> Self {
        Self {
            pieces: Vec::new(),
            said: spoken(),
            heard: SAID,
            start_sound_voice: None,
            answer: ("200 OK", POLISHED),
            change: |_| {},
            end: EndChoice::Key(PLAIN.to_string()),
            server: None,
        }
    }
}

/// `rest` run from its start to its end; the ports, the collection and
/// the request's messages, if one went out.
fn run(rest: Rest) -> (FakePorts, Arc<ContextCollection>, Option<String>) {
    let dir = tempfile::tempdir().unwrap();
    let collection = collection_with(dir.path(), &rest.pieces);
    let (url, requests) = llm_server(vec![rest.answer]);
    let ports = FakePorts::new(Script {
        recording: Some(rest.said),
        // Whatever were transcribed as a dictation would read so.
        transcription: Ok(INVENTED.to_string()),
        instruction: Ok(rest.heard.to_string()),
        own_sound_voice: rest
            .start_sound_voice
            .map(|voice| vec![(SoundType::Start, voice)])
            .unwrap_or_default(),
        own_sound_ms: Some(590),
        server_session: rest.server.clone(),
        ..Script::default()
    })
    .with_collection(collection.clone());
    let mut settings = at(
        &url,
        if rest.server.is_some() {
            server_model_settings(&url)
        } else {
            post_process_settings(&url)
        },
    );
    (rest.change)(&mut settings);
    let snapshot = taking(settings, rest.end, collection.as_ref());
    let slot = slot();
    assert!(begin_from_rest(
        &ports,
        slot,
        FromRest {
            session: 1,
            binding_id: START,
            goes: ALONG,
        },
    ));
    // A second begin for the same recording does nothing.
    assert!(!begin_from_rest(
        &ports,
        slot,
        FromRest {
            session: 1,
            binding_id: START,
            goes: ALONG,
        },
    ));
    // The app's end finds no text before it (`dictation_flow::at_exit`).
    assert_eq!(slot.text_audio(), Some(Vec::new()));
    let pending = slot
        .take(1, START)
        .expect("the instruction waits for its end");
    assert!(pending.from_rest());
    let (snapshot, pending) = at_the_end(snapshot, Some(pending));
    stopped(&snapshot, &ports);
    danywhere_core::runtime::block_on(finish_dictation(
        Dictation {
            snapshot,
            binding_id: START.to_string(),
            stop_time: Instant::now(),
            input_source: None,
            instruction: pending.map(|pending| pending.into_part()),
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

/// Whether anything of the recording was transcribed as a dictation (a
/// text section, or the whole recording).
fn dictation_transcribed(events: &[Event]) -> bool {
    events.iter().any(|event| {
        matches!(
            event,
            Event::TranscribeTextSection { .. } | Event::Transcribe { .. }
        )
    })
}

fn instruction_transcribed(events: &[Event]) -> bool {
    events
        .iter()
        .any(|event| matches!(event, Event::TranscribeInstruction { .. }))
}

fn enabled_text(collection: &ContextCollection) -> Vec<String> {
    collection
        .pieces()
        .into_iter()
        .filter(|piece| piece.role == Role::Text && !piece.disabled)
        .map(|piece| piece.text)
        .collect()
}

const THREE: [(&str, Role, i64); 3] = [
    (MAIL, Role::Text, BEGAN - 9_000),
    (PARAGRAPH, Role::Text, BEGAN - 6_000),
    ("Viele Grüße", Role::Text, BEGAN - 3_000),
];

// ---- His case: the pieces, the instruction, the result goes in -------------

#[test]
fn the_instruction_works_on_no_one_and_three_pieces_as_one_after_a_cut_does() {
    let cases: [&[(&str, Role, i64)]; 3] = [&[], &THREE[..1], &THREE];
    for pieces in cases {
        // The same instruction alone after a cut with nothing before it.
        let (_, _, after_cut) = instruction_heard(pieces, "", SAID, POLISHED, None);
        let (ports, collection, request) = run(Rest {
            pieces: pieces.to_vec(),
            ..Rest::default()
        });
        let request = request.expect("a request");
        assert_eq!(
            Some(request.as_str()),
            after_cut.as_deref(),
            "{} pieces",
            pieces.len()
        );
        assert!(request.contains(SAID), "{request}");
        for (text, ..) in pieces {
            assert!(request.contains(text), "{text}: {request}");
        }
        assert!(!request.contains(INVENTED), "{request}");
        let events = ports.take_events();
        assert!(!dictation_transcribed(&events), "{events:?}");
        assert!(instruction_transcribed(&events));
        assert_eq!(pasted(&events), [TRANSLATED], "{} pieces", pieces.len());
        if !pieces.is_empty() {
            all_text_disabled(&collection);
        }
        // History: no dictation, the instruction and its result.
        let entry = &ports.entries()[0];
        assert_eq!(entry.transcription_text, "");
        assert_eq!(entry.spoken_instruction.as_deref(), Some(SAID));
        assert_eq!(
            entry.versions.last().map(|version| version.text.as_str()),
            Some(TRANSLATED)
        );
    }
}

#[test]
fn the_pieces_go_in_their_order_each_a_part_of_its_own() {
    let (_, _, request) = run(Rest {
        pieces: THREE.to_vec(),
        ..Rest::default()
    });
    let request = request.expect("a request");
    let at = |text: &str| request.find(text).expect(text);
    assert!(at(MAIL) < at(PARAGRAPH) && at(PARAGRAPH) < at("Viele Grüße"));
    assert!(
        request.contains("<part number=\"3\" kind=\"selected\" from=\"Mail\">"),
        "{request}"
    );
}

#[test]
fn the_context_goes_along_as_the_end_says_and_earlier_dictations_never() {
    for send_collected in [true, false] {
        let change: fn(&mut AppSettings) = if send_collected {
            |settings| {
                for end in settings.end_keys.iter_mut() {
                    end.send_context = true;
                    end.send_collected_context = true;
                }
            }
        } else {
            |settings| {
                for end in settings.end_keys.iter_mut() {
                    end.send_context = true;
                    end.send_collected_context = false;
                }
            }
        };
        let (ports, collection, request) = run(Rest {
            pieces: vec![
                (MAIL, Role::Text, BEGAN - 5_000),
                (CONTEXT_MAIL, Role::Context, BEGAN - 4_000),
            ],
            change,
            ..Rest::default()
        });
        let request = request.expect("a request");
        assert!(request.contains(MAIL), "{request}");
        assert_eq!(
            request.contains(CONTEXT_MAIL),
            send_collected,
            "{send_collected}: {request}"
        );
        // Earlier dictations never go along with an instruction alone.
        assert!(!request.contains("earlier_dictations"), "{request}");
        assert_eq!(pasted(&ports.take_events()), [TRANSLATED]);
        // The context stays as it is.
        assert_eq!(left(&collection, Role::Context), [CONTEXT_MAIL]);
    }
}

// ---- When nothing can be carried out ----------------------------------------

#[test]
fn in_a_profile_that_never_post_processes_it_is_an_ordinary_dictation() {
    let (ports, collection, request) = run(Rest {
        pieces: vec![(MAIL, Role::Text, BEGAN - 5_000)],
        change: |settings| {
            settings.post_process_mode = danywhere_core::settings::PostProcessMode::Never
        },
        ..Rest::default()
    });
    assert!(request.is_none(), "{request:?}");
    let events = ports.take_events();
    assert!(!instruction_transcribed(&events), "{events:?}");
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::Transcribe { samples, .. } if *samples == 48_000)),
        "the whole recording as a dictation: {events:?}"
    );
    assert_eq!(pasted(&events), [format!("{MAIL}\n\n{INVENTED}")]);
    all_text_disabled(&collection);
    let entry = &ports.entries()[0];
    assert_eq!(entry.transcription_text, INVENTED);
    assert_eq!(entry.spoken_instruction, None);
}

/// "Insert" where no key ends it (`transcription_coordinator::insert_offer`):
/// what was said goes in as it was spoken, in every mode, and nobody is asked.
#[test]
fn insert_makes_it_an_ordinary_dictation_whatever_the_mode() {
    use danywhere_core::settings::PostProcessMode::{Always, WithInstructionKey};
    let changes: [fn(&mut AppSettings); 2] = [
        |settings| settings.post_process_mode = WithInstructionKey,
        |settings| settings.post_process_mode = Always,
    ];
    for change in changes {
        let (ports, _, request) = run(Rest {
            change,
            end: EndChoice::AsSpoken,
            ..Rest::default()
        });
        assert!(request.is_none(), "{request:?}");
        let events = ports.take_events();
        assert_eq!(pasted(&events), [INVENTED]);
        assert!(raised(&events).is_empty(), "{events:?}");
        let entries = ports.entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].transcription_text, INVENTED);
        assert_eq!(entries[0].post_processed_text, None);
    }
}

/// Inserts nothing, keeps the pieces enabled, raises a notice; the
/// instruction never goes in as the text.
fn nothing_went_in(ports: &FakePorts, collection: &ContextCollection) -> Notice {
    let events = ports.take_events();
    let pasted = pasted(&events);
    assert!(pasted.is_empty(), "{pasted:?}");
    assert_eq!(enabled_text(collection), [MAIL]);
    raised(&events).pop().expect("a notice")
}

#[test]
fn before_post_processing_is_set_up_nothing_goes_in_and_the_notice_says_why() {
    let (ports, collection, request) = run(Rest {
        pieces: vec![(MAIL, Role::Text, BEGAN - 5_000)],
        change: |settings| {
            settings.post_process_api_keys.clear();
            settings.post_process_setup.finished = true;
        },
        ..Rest::default()
    });
    assert!(request.is_none(), "{request:?}");
    let notice = nothing_went_in(&ports, &collection);
    assert!(
        notice
            .detail
            .as_deref()
            .unwrap_or_default()
            .contains("no-api-key"),
        "{notice:?}"
    );
}

#[test]
fn a_provider_that_fails_puts_nothing_in() {
    let (ports, collection, request) = run(Rest {
        pieces: vec![(MAIL, Role::Text, BEGAN - 5_000)],
        answer: ("500 Internal Server Error", r#"{"error":"down"}"#),
        ..Rest::default()
    });
    assert!(request.is_some());
    let notice = nothing_went_in(&ports, &collection);
    assert_eq!(notice.code, NoticeCode::PostProcessFailed, "{notice:?}");
    assert_nothing_inserted(&notice);
}

/// The notice of a post-processing that failed says, as after a cut, that
/// nothing went in and the pieces stay.
fn assert_nothing_inserted(notice: &Notice) {
    let detail: serde_json::Value =
        serde_json::from_str(notice.detail.as_deref().expect("a detail")).unwrap();
    assert_eq!(detail["pieces_kept"], "nothing_inserted", "{notice:?}");
}

#[test]
fn an_answer_without_a_text_puts_nothing_in() {
    for answer in [
        r#"{"choices":[{"message":{"content":""}}]}"#,
        // The instruction itself, word for word.
        r#"{"choices":[{"message":{"content":"mach daraus eine freundliche Antwort"}}]}"#,
    ] {
        let (ports, collection, request) = run(Rest {
            pieces: vec![(MAIL, Role::Text, BEGAN - 5_000)],
            answer: ("200 OK", answer),
            ..Rest::default()
        });
        assert!(request.is_some());
        let notice = nothing_went_in(&ports, &collection);
        assert_eq!(notice.code, NoticeCode::PostProcessFailed, "{answer}");
        assert_nothing_inserted(&notice);
    }
}

// ---- Only the start sound, and noise beside it ------------------------------

#[test]
fn only_the_start_sound_then_the_end_is_an_empty_dictation() {
    // The sound at several volumes: the detector heard it for 160 ms,
    // 480 ms and 960 ms; with a noise beside it, up to 128 ms of voice
    // the sound doesn't account for.
    for (voiced, noise_ms) in [(10, 0), (30, 0), (60, 0), (30, 64), (60, 128)] {
        let sound_ms = voiced * 16 - noise_ms;
        let (ports, collection, request) = run(Rest {
            pieces: vec![(MAIL, Role::Text, BEGAN - 5_000)],
            said: section_with_voice(24_000, voiced),
            start_sound_voice: Some(sound_ms),
            ..Rest::default()
        });
        assert!(
            request.is_none(),
            "{voiced}: nothing is made up: {request:?}"
        );
        let events = ports.take_events();
        assert!(!dictation_transcribed(&events), "{voiced}: {events:?}");
        assert!(!instruction_transcribed(&events), "{voiced}: {events:?}");
        assert!(pasted(&events).is_empty(), "{voiced}: {events:?}");
        assert_eq!(enabled_text(&collection), [MAIL], "{voiced}");
    }
}

#[test]
fn an_instruction_said_into_the_start_sound_is_heard() {
    // 480 ms of voice, of which the sound accounts for 300 ms: 180 ms said.
    let (ports, _, request) = run(Rest {
        pieces: vec![(MAIL, Role::Text, BEGAN - 5_000)],
        said: section_with_voice(24_000, 30),
        start_sound_voice: Some(300),
        ..Rest::default()
    });
    assert!(request.expect("a request").contains(SAID));
    let events = ports.take_events();
    assert!(!dictation_transcribed(&events), "{events:?}");
    assert_eq!(pasted(&events), [TRANSLATED]);
}

#[test]
fn nothing_said_at_all_is_an_empty_dictation() {
    let (ports, collection, request) = run(Rest {
        pieces: vec![(MAIL, Role::Text, BEGAN - 5_000)],
        said: section_with_voice(24_000, 0),
        ..Rest::default()
    });
    assert!(request.is_none(), "{request:?}");
    let events = ports.take_events();
    assert!(!dictation_transcribed(&events) && !instruction_transcribed(&events));
    assert!(pasted(&events).is_empty());
    assert_eq!(enabled_text(&collection), [MAIL]);
}

// ---- Through a server --------------------------------------------------------

#[test]
fn through_a_server_the_job_is_the_instruction_on_the_pieces_alone() {
    let server = server_with_a_session();
    server.answers(Ok(danywhere_core::post_process_job::JobDone {
        text: "vom Server".to_string(),
        ..Default::default()
    }));
    let (ports, collection, request) = run(Rest {
        pieces: vec![
            (MAIL, Role::Text, BEGAN - 5_000),
            (PARAGRAPH, Role::Text, BEGAN - 4_000),
        ],
        server: Some(server.clone()),
        ..Rest::default()
    });
    assert!(
        request.is_none(),
        "the provider is asked nothing: {request:?}"
    );
    let ran = server.ran();
    assert_eq!(ran.len(), 1);
    let job = &ran[0].1;
    // The pieces are the text, joined for a server that doesn't say it
    // knows parts; what was said is the instruction; no earlier dictation
    // goes along, nor anything else as context.
    assert_eq!(job.text, format!("{MAIL}\n\n{PARAGRAPH}"));
    assert_eq!(job.instruction.as_deref(), Some(SAID));
    assert!(
        job.context
            .as_ref()
            .is_none_or(|context| context.earlier.is_empty()),
        "{:?}",
        job.context.as_ref().map(|context| context.earlier.len())
    );
    let events = ports.take_events();
    assert!(!dictation_transcribed(&events), "{events:?}");
    assert_eq!(pasted(&events), ["vom Server"]);
    assert_eq!(enabled_text(&collection), Vec::<String>::new());
}

/// The local model, as the runner of a job holds it: answers `text` and
/// keeps the one message it was asked.
struct LocalModel {
    text: &'static str,
    asked: std::sync::Mutex<Vec<String>>,
}

impl danywhere_llm::flow::Model for LocalModel {
    fn provider_id(&self) -> &str {
        danywhere_core::settings::LOCAL_MODEL_PROVIDER_ID
    }

    fn structured(&self) -> bool {
        false
    }

    async fn ask_structured(
        &self,
        _system: String,
        _user: String,
        _schema: serde_json::Value,
        _answer_limit: Option<u64>,
    ) -> Result<danywhere_llm::flow::Answer, danywhere_llm::flow::AskError> {
        unreachable!("no schema")
    }

    async fn ask(
        &self,
        message: String,
        _answer_limit: Option<u64>,
    ) -> Result<danywhere_llm::flow::Answer, danywhere_llm::flow::AskError> {
        self.asked.lock().unwrap().push(message);
        Ok(danywhere_llm::flow::Answer {
            content: Some(self.text.to_string()),
            effort_ignored: false,
            form: danywhere_llm::flow::AnswerForm::Text,
        })
    }
}

#[test]
fn a_provider_a_server_and_the_local_model_get_the_same_request_and_give_the_same_result() {
    let pieces = vec![
        (MAIL, Role::Text, BEGAN - 5_000),
        (PARAGRAPH, Role::Text, BEGAN - 4_000),
    ];
    // A provider from this computer, without a schema.
    let (ports, _, provider_request) = run(Rest {
        pieces: pieces.clone(),
        ..Rest::default()
    });
    let provider_request = provider_request.expect("a request");
    assert_eq!(pasted(&ports.take_events()), [TRANSLATED]);

    // The same dictation through a DanyWhere server that knows every
    // requirement: its job, run by whoever holds the local model, asks
    // that very request.
    let server = danywhere_core::post_process_place::testing::FakeServer::default();
    server.connected(
        "trooper-frankfurt",
        danywhere_core::server_protocol::PostProcessOffer {
            models: vec![danywhere_core::server_protocol::OfferedLlm {
                id: SERVER_MODEL.to_string(),
            }],
            knows: danywhere_core::server_protocol::REQUIREMENTS
                .iter()
                .map(|name| name.to_string())
                .collect(),
            ..Default::default()
        },
    );
    server.answers(Ok(danywhere_core::post_process_job::JobDone {
        text: TRANSLATED.to_string(),
        ..Default::default()
    }));
    let (ports, _, _) = run(Rest {
        pieces,
        server: Some(server.clone()),
        ..Rest::default()
    });
    assert_eq!(pasted(&ports.take_events()), [TRANSLATED]);
    let job = server.ran()[0].1.clone();
    let model = LocalModel {
        text: TRANSLATED,
        asked: std::sync::Mutex::new(Vec::new()),
    };
    let outcome = danywhere_core::runtime::block_on(danywhere_llm::flow::run_job(&job, &model));
    let danywhere_llm::flow::Outcome::Done(done) = outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(done.text, TRANSLATED);
    let asked = model.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1);
    // Asked without a schema, the provider gets the one message as the
    // user's.
    assert_eq!(provider_request, format!("[user]\n{}", asked[0]));
}

#[test]
fn the_pill_crosses_the_text_pieces_out_where_the_starting_exit_leaves_them_behind() {
    use danywhere_core::workflow::{Pieces, PiecesOverride, RuleOverride};
    let dir = tempfile::tempdir().unwrap();
    let (url, _requests) = llm_server(vec![]);
    let values = ProfileValues::from_settings(&at(&url, post_process_settings(&url)));
    let factory = Pieces::factory();
    let without_text = factory.with(Some(&PiecesOverride {
        text: Some(RuleOverride {
            along: Some(false),
            ..RuleOverride::default()
        }),
        ..PiecesOverride::default()
    }));
    // The text side follows the exit's text rule; the context stays as it
    // was: it goes along wherever the profile post-processes.
    let crossed = goes_from_rest(&values, &without_text);
    assert!(!crossed.text);
    assert!(crossed.context);
    assert_eq!(goes_from_rest(&values, &factory), ALONG);
    let mut never = values.clone();
    never.post_process_mode = danywhere_core::settings::PostProcessMode::Never;
    assert!(!goes_from_rest(&never, &factory).context);
    // What the start tells the pill is what it was handed, both sides.
    for goes in [crossed, ALONG] {
        let ports = FakePorts::new(Script::default())
            .with_collection(collection_with(dir.path(), &[("Absatz", Role::Text, 1)]));
        let slot = slot();
        assert!(begin_from_rest(
            &ports,
            slot,
            FromRest {
                session: 7,
                binding_id: START,
                goes,
            },
        ));
        assert_eq!(ports.text_goes_told(), vec![goes.text]);
        assert_eq!(
            ports
                .collected_told()
                .iter()
                .map(|(session, context, taken)| (*session, *context, taken.is_none()))
                .collect::<Vec<_>>(),
            vec![(7, goes.context, true)]
        );
        slot.discard();
    }
}
