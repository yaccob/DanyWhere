//! A spoken instruction alone, with nothing to work on: its request says
//! what its result is on every way (the fixed form with and without a
//! schema, the local model, a job off the wire, and under a prompt with
//! `${output}` the fixed form too, the prompt without the placeholder), and an answer that is the instruction itself, word for word, is
//! no text (`reply_check`, rule 6). Beside a dictated text, an old entry's
//! kept selection, text pieces or collected context it is no text either, nor is an entry
//! per part that is the instruction; where what the model was given holds
//! the instruction as a sentence of its own, the same answer goes in.

use super::*;
use danywhere_core::collected_context::{with_pieces, ContextPiece};
use danywhere_core::context_collection::{PartKind as TextKind, TextPart};
use danywhere_core::dictation_context::ContextBlock;
use danywhere_core::post_process_failure::FailureReason;

const SAID: &str = "Übersetze das bitte auf Englisch.";
const OWN: &str = "Fix this: ${output}";
const WITH_ENTRIES: &str = "When it only points to a text that isn't there, your result is one empty entry.</rule>\n<data>\nÜbersetze das bitte auf Englisch.\n</data>\n</section>";
const AS_TEXT: &str = "When it only points to a text that isn't there, your whole answer is the word NO_TEXT.</rule>\n<data>\nÜbersetze das bitte auf Englisch.\n</data>\n</section>";

fn alone() -> Request<'static> {
    Request {
        instruction: Some(SAID),
        ..dictation("")
    }
}

fn own_form() -> Vec<String> {
    vec![OWN.to_string()]
}

fn failed(outcome: Outcome) -> FailureReason {
    match outcome {
        Outcome::Failed(reason) => reason,
        other => panic!("not failed: {other:?}"),
    }
}

/// What `model` was asked first, as one text.
fn sent(model: &Scripted) -> String {
    match &model.asked()[0] {
        Asked::Structured { system, user, .. } => format!("{system}\n\n{user}"),
        Asked::Single { message, .. } => message.clone(),
    }
}

#[test]
fn the_request_says_what_the_result_of_an_instruction_alone_is_on_every_way() {
    for (provider, structured, answer, ends) in [
        ("openai", true, json(""), WITH_ENTRIES),
        ("sharplight", true, json(""), WITH_ENTRIES),
        (LOCAL_MODEL_PROVIDER_ID, true, json(""), WITH_ENTRIES),
        ("anthropic", false, text(""), AS_TEXT),
    ] {
        let model = Scripted::new(provider, structured, vec![answer]);
        let _ = block_on(run(&alone(), &model));
        assert!(sent(&model).ends_with(ends), "{provider}: {}", sent(&model));
    }
    // A job off the wire, as a server runs it.
    let job = Job {
        instruction: Some(SAID.to_string()),
        prompts: vec![JobPrompt {
            name: "Clean".to_string(),
            text: CLEAN.to_string(),
        }],
        request_id: Some(ID.to_string()),
        ..Job::default()
    };
    let model = Scripted::new("sharplight", true, vec![json("")]);
    let _ = block_on(run_job(&job, &model));
    assert!(sent(&model).ends_with(WITH_ENTRIES), "{}", sent(&model));
    // A prompt with `${output}`: nothing to put in its place, so the fixed
    // form, with the prompt without the placeholder.
    let own = own_form();
    let request = Request {
        instructions: OWN,
        prompts: &own,
        ..alone()
    };
    let without = vec!["Fix this:".to_string()];
    let fixed = Request {
        instructions: "Fix this:",
        prompts: &without,
        ..alone()
    };
    for (structured, ends) in [(true, WITH_ENTRIES), (false, AS_TEXT)] {
        let answer = || if structured { json("") } else { text("") };
        let model = Scripted::new("openai", structured, vec![answer()]);
        let _ = block_on(run(&request, &model));
        assert!(
            sent(&model).ends_with(ends),
            "{structured}: {}",
            sent(&model)
        );
        assert!(!sent(&model).contains("${output}"), "{}", sent(&model));
        let same = Scripted::new("openai", structured, vec![answer()]);
        let _ = block_on(run(&fixed, &same));
        assert_eq!(model.asked(), same.asked(), "{structured}");
        assert_eq!(model.schemas(), same.schemas(), "{structured}");
    }
}

/// With a piece to work on, a prompt with `${output}` keeps its own form.
#[test]
fn with_a_piece_a_prompt_with_the_placeholder_keeps_its_own_form() {
    let block = with_pieces(None, vec![piece()], "", Some(SAID));
    let own = own_form();
    let request = Request {
        instructions: OWN,
        prompts: &own,
        context: block.as_ref(),
        ..alone()
    };
    let model = Scripted::new("openai", true, vec![json_field("Good morning.")]);
    let _ = block_on(run(&request, &model));
    assert_eq!(
        model.schemas(),
        vec![prompt_frame::transcription_output_schema()]
    );
    assert!(!sent(&model).contains("NO_TEXT"));
}

fn piece() -> ContextPiece {
    ContextPiece {
        text: "Guten Morgen zusammen.".to_string(),
        app: Some("Mail".to_string()),
    }
}

#[test]
fn the_instruction_itself_comes_back_as_no_text_on_every_way() {
    for (provider, structured, answer) in [
        ("openai", true, json(SAID)),
        ("sharplight", true, json(SAID)),
        (LOCAL_MODEL_PROVIDER_ID, true, json(SAID)),
        ("anthropic", false, text(SAID)),
    ] {
        let model = Scripted::new(provider, structured, vec![answer]);
        assert_eq!(
            failed(block_on(run(&alone(), &model))),
            FailureReason::ImplausibleReply,
            "{provider} {structured}"
        );
    }
    let own = own_form();
    let request = Request {
        instructions: OWN,
        prompts: &own,
        ..alone()
    };
    for (structured, answer) in [(true, json(SAID)), (false, text(SAID))] {
        let model = Scripted::new("openai", structured, vec![answer]);
        assert_eq!(
            failed(block_on(run(&request, &model))),
            FailureReason::ImplausibleReply,
            "${{output}} {structured}"
        );
    }
    let job = Job {
        instruction: Some(SAID.to_string()),
        prompts: vec![JobPrompt {
            name: "Clean".to_string(),
            text: CLEAN.to_string(),
        }],
        request_id: Some(ID.to_string()),
        ..Job::default()
    };
    let model = Scripted::new("sharplight", true, vec![json(SAID)]);
    assert_eq!(
        failed(block_on(run_job(&job, &model))),
        FailureReason::ImplausibleReply
    );
}

#[test]
fn with_something_that_holds_it_or_in_other_words_the_answer_goes_in() {
    // A piece that holds the instruction as a sentence of its own.
    let holds = ContextPiece {
        text: "Guten Morgen zusammen. Übersetze das bitte auf Englisch.".to_string(),
        app: Some("Mail".to_string()),
    };
    let block = with_pieces(None, vec![holds], "", Some(SAID));
    let request = Request {
        context: block.as_ref(),
        ..alone()
    };
    let model = Scripted::new("openai", true, vec![json(SAID)]);
    assert_eq!(done_text(block_on(run(&request, &model))), SAID);

    // In other words, it is the request's to keep it from coming.
    let model = Scripted::new("openai", true, vec![json("Translate this into English.")]);
    assert_eq!(
        done_text(block_on(run(&alone(), &model))),
        "Translate this into English."
    );
}

// Beside something to work on: the real dictation whose section after the
// instruction's key held only noise, which the speech model wrote as two
// words, and a model that answered with exactly those words in the place
// of the text.

/// What the speech model wrote of the noise after the instruction's key.
const HEARD: &str = "Chaude Contemporá";
/// An invented dictation of two sentences.
const TWO_SENTENCES: &str =
    "Der Zug nach Linz fährt um acht Uhr ab. Bitte sei zehn Minuten vorher am Bahnsteig.";

/// The dictation [`TWO_SENTENCES`] with the instruction [`HEARD`].
fn beside_the_text() -> Request<'static> {
    Request {
        instruction: Some(HEARD),
        ..dictation(TWO_SENTENCES)
    }
}

/// The ways of a request from this computer, each with the answer that is
/// only `answer`: with a schema to a provider, a server's chat model and
/// the local model, and as one message.
fn every_way(answer: &str) -> Vec<(&'static str, bool, Result<Answer, AskError>)> {
    vec![
        ("openai", true, json(answer)),
        ("sharplight", true, json(answer)),
        (LOCAL_MODEL_PROVIDER_ID, true, json(answer)),
        ("anthropic", false, text(answer)),
    ]
}

#[test]
fn beside_a_dictated_text_the_instruction_itself_is_no_text_on_every_way() {
    for (provider, structured, answer) in every_way(HEARD) {
        let model = Scripted::new(provider, structured, vec![answer]);
        assert_eq!(
            failed(block_on(run(&beside_the_text(), &model))),
            FailureReason::ImplausibleReply,
            "{provider} {structured}"
        );
    }
    // A prompt with `${output}` in its own form, after its schema and as
    // one message.
    let own = own_form();
    let request = Request {
        instructions: OWN,
        prompts: &own,
        ..beside_the_text()
    };
    for (structured, answer) in [(true, json_field(HEARD)), (false, text(HEARD))] {
        let model = Scripted::new("openai", structured, vec![answer]);
        assert_eq!(
            failed(block_on(run(&request, &model))),
            FailureReason::ImplausibleReply,
            "${{output}} {structured}"
        );
        assert!(sent(&model).contains(TWO_SENTENCES), "{}", sent(&model));
    }
    // A job off the wire, as a server runs it with its own model and as it
    // hands it on (the same flow, another model).
    let job = Job {
        text: TWO_SENTENCES.to_string(),
        instruction: Some(HEARD.to_string()),
        prompts: vec![JobPrompt {
            name: "Clean".to_string(),
            text: CLEAN.to_string(),
        }],
        request_id: Some(ID.to_string()),
        ..Job::default()
    };
    for provider in ["sharplight", "openai"] {
        let model = Scripted::new(provider, true, vec![json(HEARD)]);
        assert_eq!(
            failed(block_on(run_job(&job, &model))),
            FailureReason::ImplausibleReply,
            "{provider}"
        );
    }
}

#[test]
fn beside_a_selection_or_collected_text_the_instruction_itself_is_no_text() {
    // The selection an old entry kept, which its redo sends as the last
    // piece and the instruction reworks.
    let rework = danywhere_core::collected_context::with_kept_selection(
        with_pieces(
            None,
            vec![ContextPiece {
                text: TWO_SENTENCES.to_string(),
                app: Some("Mail".to_string()),
            }],
            "",
            Some(HEARD),
        )
        .expect("a block with the kept selection"),
        Some(danywhere_core::dictation_context::KeptSelection {
            text: TWO_SENTENCES.to_string(),
            used: danywhere_core::text_selection::SelectionUse::Rework,
        }),
    );
    assert!(rework.kept_selection.is_some());
    // Text pieces beside what was spoken.
    let parts = ContextBlock {
        text_parts: vec![
            TextPart {
                kind: TextKind::Spoken,
                text: "hier ist die nachricht".to_string(),
            },
            TextPart {
                kind: TextKind::Piece {
                    app: Some("Mail".to_string()),
                },
                text: TWO_SENTENCES.to_string(),
            },
        ],
        ..ContextBlock::default()
    };
    let joined = danywhere_core::context_collection::join_parts(&parts.text_parts);
    // Collected context.
    let context = with_pieces(None, vec![piece()], TWO_SENTENCES, Some(HEARD))
        .expect("a block with the piece");
    for (name, text, block) in [
        ("rework", "", &rework),
        ("parts", joined.as_str(), &parts),
        ("context", TWO_SENTENCES, &context),
    ] {
        let request = Request {
            text,
            context: Some(block),
            ..beside_the_text()
        };
        for (provider, structured, answer) in every_way(HEARD) {
            let model = Scripted::new(provider, structured, vec![answer]);
            assert_eq!(
                failed(block_on(run(&request, &model))),
                FailureReason::ImplausibleReply,
                "{name} {provider} {structured}"
            );
        }
    }
    // An entry per part, one of them only the instruction: that part's
    // text would be lost.
    let request = Request {
        text: &joined,
        context: Some(&parts),
        ..beside_the_text()
    };
    let model = Scripted::new(
        "openai",
        true,
        vec![entries(&["Hier ist die Nachricht:", HEARD])],
    );
    assert_eq!(
        failed(block_on(run(&request, &model))),
        FailureReason::ImplausibleReply
    );
    let model = Scripted::new(
        "anthropic",
        false,
        vec![text(&format!("Hier ist die Nachricht:\n\n{HEARD}"))],
    );
    assert_eq!(
        failed(block_on(run(&request, &model))),
        FailureReason::ImplausibleReply
    );
}

#[test]
fn where_the_text_holds_the_instruction_or_the_answer_is_more_it_goes_in() {
    // The dictated text is the instruction's words, or holds them as a
    // sentence of its own: the answer may be right.
    for said in [
        "Chaude Contemporá.",
        "Wie heißt das Café? Chaude Contemporá.",
    ] {
        let request = Request {
            instruction: Some(HEARD),
            ..dictation(said)
        };
        for (provider, structured, answer) in every_way(HEARD) {
            let model = Scripted::new(provider, structured, vec![answer]);
            assert_eq!(
                done_text(block_on(run(&request, &model))),
                HEARD,
                "{said} {provider}"
            );
        }
    }
    // An instruction with its result in it answers with a part of itself.
    let request = Request {
        instruction: Some("Schreib nur: Danke!"),
        ..dictation(TWO_SENTENCES)
    };
    let model = Scripted::new("openai", true, vec![json("Danke!")]);
    assert_eq!(done_text(block_on(run(&request, &model))), "Danke!");
    // Other words are the request's to prevent, not this rule's.
    let model = Scripted::new("openai", true, vec![json("Chaude contemporaine")]);
    assert_eq!(
        done_text(block_on(run(&beside_the_text(), &model))),
        "Chaude contemporaine"
    );
}

/// The word an instruction alone answers with where it points to a text
/// that isn't there counts as an empty answer on every way and goes in
/// nowhere; where something went along, it is a text.
#[test]
fn the_word_for_no_text_is_an_empty_answer_on_every_way() {
    for (provider, structured, answer) in [
        ("openai", true, json("NO_TEXT")),
        ("sharplight", true, json("NO_TEXT")),
        (LOCAL_MODEL_PROVIDER_ID, true, json("NO_TEXT")),
        ("anthropic", false, text("NO_TEXT")),
        ("anthropic", false, text("```\nNO_TEXT\n```")),
    ] {
        let model = Scripted::new(provider, structured, vec![answer]);
        assert_eq!(
            failed(block_on(run(&alone(), &model))),
            FailureReason::EmptyReply,
            "{provider} {structured}"
        );
    }
    let own = own_form();
    let request = Request {
        instructions: OWN,
        prompts: &own,
        ..alone()
    };
    for (structured, answer) in [(true, json("NO_TEXT")), (false, text("NO_TEXT."))] {
        let model = Scripted::new("openai", structured, vec![answer]);
        assert_eq!(
            failed(block_on(run(&request, &model))),
            FailureReason::EmptyReply,
            "${{output}} {structured}"
        );
    }
    let block = with_pieces(None, vec![piece()], "", Some(SAID));
    let request = Request {
        context: block.as_ref(),
        ..alone()
    };
    let model = Scripted::new("anthropic", false, vec![text("NO_TEXT")]);
    assert_eq!(done_text(block_on(run(&request, &model))), "NO_TEXT");
}
