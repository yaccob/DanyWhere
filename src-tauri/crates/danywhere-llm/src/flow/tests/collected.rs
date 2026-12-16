//! Collected context through the flow: the four shapes of a request with
//! one and with three pieces, as a whole, for the request with a schema and
//! the one message; an instruction alone; a prompt with `${output}`; a job
//! that carries pieces; and a piece of a million characters.

use super::*;
use danywhere_core::collected_context::{with_pieces, COLLECTED_CONTEXT_TEXT};
use danywhere_core::dictation_context::build_context_block;
use danywhere_core::prompt_frame::FRAME_TEXT;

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

/// The pieces as the message must carry them, written out.
fn tagged(count: usize) -> &'static str {
    match count {
        1 => "<collected_context>\n<piece number=\"1\" from=\"Safari\">\nKommst du morgen zum Treffen?\n</piece>\n</collected_context>",
        3 => "<collected_context>\n<piece number=\"1\" from=\"Safari\">\nKommst du morgen zum Treffen?\n</piece>\n<piece number=\"2\" from=\"Mail\">\nGrüße von Marek Nowak\n</piece>\n<piece number=\"3\">\nListe:\n- Brot\n- Milch\n</piece>\n</collected_context>",
        _ => unreachable!(),
    }
}

/// The block of one earlier dictation, as the app builds it.
fn earlier_block() -> ContextBlock {
    context_from_parts(&[EARLIER.to_string()], &[], None, CLEAN).expect("a block")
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

#[test]
fn the_four_shapes_go_out_as_a_whole_with_one_and_with_three_pieces() {
    let base = format!("{FRAME_TEXT}\n\nInstructions:\n{CLEAN}");
    let context = build_context_block(&[EARLIER.to_string()], &[], true);
    let transcript = format!("<transcript>\n{SPOKEN}\n</transcript>");
    for count in [1, 3] {
        let pieces = if count == 1 {
            one_piece()
        } else {
            three_pieces()
        };
        let cases = [
            ("none", false, Vec::new(), base.clone(), transcript.clone()),
            (
                "earlier",
                true,
                Vec::new(),
                format!("{base}\n\n{context}"),
                transcript.clone(),
            ),
            (
                "pieces",
                false,
                pieces.clone(),
                format!("{base}\n\n{COLLECTED_CONTEXT_TEXT}"),
                format!("{transcript}\n\n{}", tagged(count)),
            ),
            (
                "both",
                true,
                pieces.clone(),
                format!("{base}\n\n{context}\n\n{COLLECTED_CONTEXT_TEXT}"),
                format!("{transcript}\n\n{}", tagged(count)),
            ),
        ];
        for (name, earlier, pieces, system, user) in cases {
            let block = shape(earlier, &pieces, SPOKEN, None);
            assert_eq!(
                asked_for(true, SPOKEN, None, block.as_ref()),
                vec![Asked::Structured {
                    system: system.clone(),
                    user: user.clone(),
                    answer_limit: None,
                }],
                "{name} with {count}"
            );
            assert_eq!(
                asked_for(false, SPOKEN, None, block.as_ref()),
                vec![Asked::Single {
                    message: format!("{system}\n\n{user}"),
                    answer_limit: None,
                }],
                "{name} with {count}"
            );
        }
    }
}

#[test]
fn an_instruction_alone_goes_with_the_pieces_and_without_the_earlier_dictations() {
    const SAID: &str = "beantworte die Frage";
    let block = shape(true, &three_pieces(), "", Some(SAID));
    let frame = FRAME_TEXT.replacen(
        "If the dictation is empty, output nothing.",
        "This time nothing was dictated, on purpose: carry out the spoken instruction and answer only with its result.",
        1,
    );
    let system = format!(
        "{frame}\n\nInstructions:\n{CLEAN}\n\n{COLLECTED_CONTEXT_TEXT}\n\n<spoken_instruction>\n{}\n{SAID}\n</spoken_instruction>",
        prompt_frame::SPOKEN_INSTRUCTION_TEXT
    );
    let user = format!("<transcript>\n\n</transcript>\n\n{}", tagged(3));
    assert_eq!(
        asked_for(true, "", Some(SAID), block.as_ref()),
        vec![Asked::Structured {
            system: system.clone(),
            user: user.clone(),
            answer_limit: None,
        }]
    );
    assert_eq!(
        asked_for(false, "", Some(SAID), block.as_ref()),
        vec![Asked::Single {
            message: format!("{system}\n\n{user}"),
            answer_limit: None,
        }]
    );
}

#[test]
fn a_repeated_instruction_stays_the_last_line_after_the_pieces() {
    const SAID: &str = "übersetze ins Englische";
    let block = shape(false, &one_piece(), SPOKEN, Some(SAID));
    let asked = asked_for(true, SPOKEN, Some(SAID), block.as_ref());
    let (system, user) = structured(&asked, 0);
    assert_eq!(
        user,
        format!(
            "<transcript>\n{SPOKEN}\n</transcript>\n\n{}\n\n{} {SAID}",
            tagged(1),
            prompt_frame::SPOKEN_INSTRUCTION_LABEL
        )
    );
    assert!(system.contains(&format!(
        "{COLLECTED_CONTEXT_TEXT}\n\n<spoken_instruction>\n{SAID}\n</spoken_instruction>"
    )));
}

#[test]
fn a_prompt_with_the_placeholder_gets_the_pieces_after_its_transcript_and_their_explanation() {
    const OWN: &str = "Fix this: ${output}";
    let block = shape(false, &one_piece(), SPOKEN, None);
    let request = Request {
        instructions: OWN,
        context: block.as_ref(),
        ..dictation(SPOKEN)
    };
    let model = Scripted::new("openai", true, vec![json(WRITTEN)]);
    block_on(ask(&request, &model)).expect("an answer");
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

#[test]
fn a_piece_of_a_million_characters_goes_along_whole_and_quickly() {
    let long: String = "Wort ".repeat(200_000);
    assert_eq!(long.chars().count(), 1_000_000);
    let block = shape(false, &[piece(&long, Some("Safari"))], SPOKEN, None);
    let request = Request {
        context: block.as_ref(),
        ..dictation(SPOKEN)
    };
    for structured in [true, false] {
        let answer = if structured {
            json_answer()
        } else {
            super::text(WRITTEN)
        };
        let model = Scripted::new("openai", structured, vec![answer]);
        let started = std::time::Instant::now();
        block_on(ask(&request, &model)).expect("an answer");
        let took = started.elapsed();
        println!("structured {structured}: the request with a piece of 1,000,000 characters took {took:?}");
        let sent = match &model.asked()[0] {
            Asked::Structured { user, .. } => user.clone(),
            Asked::Single { message, .. } => message.clone(),
        };
        assert!(sent.contains(&format!(
            "<piece number=\"1\" from=\"Safari\">\n{long}\n</piece>"
        )));
        // Linear work on 1,000,000 characters takes a few milliseconds, a
        // busy machine's included; a quadratic pass over its bytes takes
        // seconds even as plain memory moves.
        assert!(took < Duration::from_secs(2), "{took:?}");
    }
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
