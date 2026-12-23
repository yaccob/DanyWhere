//! Collected context through the flow: the four shapes of a request with
//! one and with three pieces, as a whole, for the request with a schema and
//! the one message; an instruction alone; a prompt with `${output}`; a job
//! that carries pieces; and a piece of a million characters, whose work
//! grows linearly with its length.

use super::allocated::Took;
use super::*;
use danywhere_core::collected_context::{with_pieces, COLLECTED_CONTEXT_TEXT};
use danywhere_core::llm_request::{Answering, Contents, Part, PartKind};

const EARLIER: &str = "Wir treffen uns am Montag.";

fn piece(text: &str, app: Option<&str>) -> ContextPiece {
    ContextPiece {
        text: text.to_string(),
        app: app.map(str::to_string),
    }
}

fn one_piece() -> Vec<ContextPiece> {
    vec![piece("Kommst du morgen zum Treffen?", Some("Safari"))]
}

fn three_pieces() -> Vec<ContextPiece> {
    vec![
        piece("Kommst du morgen zum Treffen?", Some("Safari")),
        piece("Grüße von Marek Nowak", Some("Mail")),
        piece("Liste:\n- Brot\n- Milch", None),
    ]
}

/// The pieces as the message of the old form carries them (a prompt with
/// `${output}`), written out.
fn tagged(count: usize) -> &'static str {
    match count {
        1 => "<collected_context>\n<piece number=\"1\" from=\"Safari\">\nKommst du morgen zum Treffen?\n</piece>\n</collected_context>",
        _ => unreachable!(),
    }
}

/// The block of one earlier dictation, as the app builds it.
fn earlier_block() -> ContextBlock {
    context_from_parts(&[EARLIER.to_string()], &[], CLEAN).expect("a block")
}

/// The block of a shape: earlier dictations or not, `pieces` or none.
fn shape(
    earlier: bool,
    pieces: &[ContextPiece],
    text: &str,
    said: Option<&str>,
) -> Option<ContextBlock> {
    with_pieces(earlier.then(earlier_block), pieces.to_vec(), text, said)
}

/// What `model` was asked for a request with `block`.
fn asked_for(
    structured: bool,
    text: &str,
    said: Option<&str>,
    block: Option<&ContextBlock>,
) -> Vec<Asked> {
    let request = Request {
        text,
        instruction: said,
        context: block,
        ..dictation(text)
    };
    let answer = if structured {
        json(WRITTEN)
    } else {
        super::text(WRITTEN)
    };
    let model = Scripted::new("openai", structured, vec![answer]);
    block_on(ask(&request, &model)).expect("an answer");
    model.asked()
}

/// The request the fixed form makes of these parts, in both ways.
fn expected(
    earlier: &[String],
    parts: &[Part<'_>],
    pieces: &[ContextPiece],
    said: Option<&str>,
) -> (Asked, Asked) {
    let prompts = vec![CLEAN.to_string()];
    let contents = Contents {
        id: ID,
        prompts: &prompts,
        terms: &[],
        replaced: &[],
        earlier,
        parts,
        last_text: &[],
        pieces,
        instruction: said,
    };
    let (system, user) = llm_request::build(&contents, Answering::Entries);
    (
        Asked::Structured {
            system,
            user,
            answer_limit: None,
        },
        Asked::Single {
            message: llm_request::one_message(&contents, Answering::Text),
            answer_limit: None,
        },
    )
}

#[test]
fn the_four_shapes_go_out_as_a_whole_with_one_and_with_three_pieces() {
    let parts = [Part {
        kind: PartKind::Spoken,
        text: SPOKEN,
    }];
    let earlier = vec![EARLIER.to_string()];
    for count in [1, 3] {
        let pieces = if count == 1 {
            one_piece()
        } else {
            three_pieces()
        };
        for (name, with_earlier, pieces) in [
            ("none", false, Vec::new()),
            ("earlier", true, Vec::new()),
            ("pieces", false, pieces.clone()),
            ("both", true, pieces.clone()),
        ] {
            let block = shape(with_earlier, &pieces, SPOKEN, None);
            let earlier: &[String] = if with_earlier { &earlier } else { &[] };
            let (with_schema, one_message) = expected(earlier, &parts, &pieces, None);
            assert_eq!(
                asked_for(true, SPOKEN, None, block.as_ref()),
                vec![with_schema],
                "{name} with {count}"
            );
            assert_eq!(
                asked_for(false, SPOKEN, None, block.as_ref()),
                vec![one_message],
                "{name} with {count}"
            );
        }
    }
}

#[test]
fn an_instruction_alone_goes_with_the_pieces_and_without_the_earlier_dictations() {
    const SAID: &str = "beantworte die Frage";
    let block = shape(true, &three_pieces(), "", Some(SAID));
    let (with_schema, one_message) = expected(&[], &[], &three_pieces(), Some(SAID));
    assert_eq!(
        asked_for(true, "", Some(SAID), block.as_ref()),
        vec![with_schema]
    );
    assert_eq!(
        asked_for(false, "", Some(SAID), block.as_ref()),
        vec![one_message]
    );
    let (system, user) = structured(&asked_for(true, "", Some(SAID), block.as_ref()), 0);
    assert!(!system.contains(EARLIER), "{system}");
    assert!(
        system.contains("Carry out this command on the context"),
        "{system}"
    );
    assert!(user.contains("name=\"context\""), "{user}");
    assert!(!user.contains("name=\"text\""), "{user}");
}

#[test]
fn a_repeated_instruction_stays_the_last_section_after_the_pieces() {
    const SAID: &str = "übersetze ins Englische";
    let block = shape(false, &one_piece(), SPOKEN, Some(SAID));
    let asked = asked_for(true, SPOKEN, Some(SAID), block.as_ref());
    let (_, user) = structured(&asked, 0);
    let context = user.find("name=\"context\"").expect("the pieces");
    let again = user
        .rfind("name=\"spoken_instruction\"")
        .expect("the instruction");
    assert!(context < again, "{user}");
    assert!(
        user.ends_with(&format!("\n<data>\n{SAID}\n</data>\n</section>")),
        "{user}"
    );
}

#[test]
fn a_prompt_with_the_placeholder_gets_the_pieces_after_its_transcript_and_their_explanation() {
    const OWN: &str = "Fix this: ${output}";
    let block = shape(false, &one_piece(), SPOKEN, None);
    let own = vec![OWN.to_string()];
    let request = Request {
        instructions: OWN,
        prompts: &own,
        context: block.as_ref(),
        ..dictation(SPOKEN)
    };
    let model = Scripted::new("openai", true, vec![json_field(WRITTEN)]);
    block_on(ask(&request, &model)).expect("an answer");
    assert_eq!(
        model.schemas(),
        vec![prompt_frame::transcription_output_schema()]
    );
    assert_eq!(
        structured(&model.asked(), 0),
        (
            format!("Fix this: \n\n{COLLECTED_CONTEXT_TEXT}"),
            format!("{SPOKEN}\n\n{}", tagged(1))
        )
    );
    let model = Scripted::new("openai", false, vec![super::text(WRITTEN)]);
    block_on(ask(&request, &model)).expect("an answer");
    assert_eq!(
        single(&model.asked(), 0),
        format!(
            "Fix this: {SPOKEN}\n\n{}\n\n{COLLECTED_CONTEXT_TEXT}",
            tagged(1)
        )
    );
}

#[test]
fn a_job_with_pieces_asks_what_the_app_asks_byte_for_byte() {
    for (text, said) in [
        (SPOKEN, None),
        (SPOKEN, Some("übersetze ins Englische")),
        ("", Some("beantworte die Frage")),
    ] {
        for structured in [true, false] {
            let block = shape(true, &three_pieces(), text, said);
            let app = asked_for(structured, text, said, block.as_ref());
            let job = Job {
                text: text.to_string(),
                instruction: said.map(str::to_string),
                prompts: vec![JobPrompt {
                    name: "Clean".to_string(),
                    text: CLEAN.to_string(),
                }],
                context: block.as_ref().and_then(JobContext::of),
                request_id: Some(ID.to_string()),
                ..Job::default()
            };
            let json = serde_json::to_string(&job).unwrap();
            let read: Job = serde_json::from_str(&json).unwrap();
            assert_eq!(read, job);
            let answer = if structured {
                json_answer()
            } else {
                super::text(WRITTEN)
            };
            let model = Scripted::new("openai", structured, vec![answer]);
            done(block_on(run_job(&read, &model)));
            assert_eq!(model.asked(), app, "{text:?} {said:?} {structured}");
        }
    }
}

fn json_answer() -> Result<Answer, AskError> {
    json(WRITTEN)
}

/// The request with a piece of `chars` characters (a multiple of five),
/// asked once, and what it took. The piece goes along whole.
fn ask_with_piece_of(chars: usize, structured: bool) -> Took {
    let long: String = "Wort ".repeat(chars / 5);
    assert_eq!(long.chars().count(), chars);
    let block = shape(false, &[piece(&long, Some("Safari"))], SPOKEN, None);
    let request = Request {
        context: block.as_ref(),
        ..dictation(SPOKEN)
    };
    let answer = if structured {
        json_answer()
    } else {
        super::text(WRITTEN)
    };
    let model = Scripted::new("openai", structured, vec![answer]);
    let took = Took::by(|| block_on(ask(&request, &model)).expect("an answer"));
    let sent = match &model.asked()[0] {
        Asked::Structured { user, .. } => user.clone(),
        Asked::Single { message, .. } => message.clone(),
    };
    assert!(sent.contains(&format!(
        "<piece number=\"1\" from=\"Safari\">\n{long}\n</piece>"
    )));
    took
}

/// Quickly: the request's work grows as the piece does. What is counted is
/// the memory it asks for, the same on every machine and under every load,
/// where a limit of two seconds failed on a busy one (0.33 s on the
/// processor in 2.1 s). The choice of the names from the piece runs on a
/// thread of its own and has its own count and limit
/// (`known_terms_choice::context`, `MOST_COMPARISONS`).
#[test]
fn a_piece_of_a_million_characters_goes_along_whole_and_quickly() {
    const LARGE: usize = 1_000_000;
    for structured in [true, false] {
        let small = ask_with_piece_of(LARGE / 8, structured);
        let large = ask_with_piece_of(LARGE, structured);
        println!(
            "structured {structured}: {LARGE} characters took {large:?}, {} took {small:?}",
            LARGE / 8
        );
        assert!(
            large.grew_as_the_text(&small, 8),
            "structured {structured}: {large:?} for eight times the text of {small:?}"
        );
        // Work that asks for no memory, a pass over the whole piece for
        // each of its characters, say, takes minutes: against that alone
        // stands a brake far from what a busy machine takes (9.4 s, measured
        // with eight busy loops and eight of these tests on two cores; 0.8 s
        // without load).
        assert!(large.time < Duration::from_secs(120), "{large:?}");
    }
}

/// The count of the test above by itself: a text cleaned once is linear, a
/// text built anew for each of its lines isn't.
#[test]
fn the_count_tells_linear_work_from_quadratic_work() {
    let text = |lines: usize| "Eine Zeile mit <Wort>\n".repeat(lines);
    let took = |lines: usize, work: fn(&str) -> String| {
        let text = text(lines);
        Took::by(|| work(&text))
    };
    let once = danywhere_core::llm_request::clean;
    assert!(took(800, once).grew_as_the_text(&took(100, once), 8));
    let line_by_line = |text: &str| {
        text.lines().fold(String::new(), |so_far, line| {
            format!("{so_far}{}\n", danywhere_core::llm_request::clean(line))
        })
    };
    let (small, large) = (took(100, line_by_line), took(800, line_by_line));
    assert!(!large.grew_as_the_text(&small, 8), "{small:?} {large:?}");
}

#[test]
fn the_local_model_s_answer_limit_counts_the_pieces_of_an_instruction_alone() {
    let long = piece(&"x".repeat(9000), Some("Mail"));
    let block = shape(false, &[long], "", Some("fasse zusammen"));
    let request = Request {
        instruction: Some("fasse zusammen"),
        context: block.as_ref(),
        ..dictation("")
    };
    let model = Scripted::new(LOCAL_MODEL_PROVIDER_ID, true, vec![json(WRITTEN)]);
    block_on(ask(&request, &model)).expect("an answer");
    match &model.asked()[0] {
        Asked::Structured { answer_limit, .. } => assert_eq!(*answer_limit, Some(4006)),
        other => panic!("{other:?}"),
    }
}
