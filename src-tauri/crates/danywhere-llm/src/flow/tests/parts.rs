//! A text in parts through the flow: what was spoken and each text piece
//! go out each by itself (`ContextBlock::text_parts`), in the form the
//! measurement's program writes them, and come back each by itself; an
//! answer that could have lost a part fails the post-processing; a model
//! without a schema gets the parts in its one message; a job carries them.

use super::*;
use danywhere_core::context_collection::{PartKind as TextKind, TextPart};
use danywhere_core::llm_request::{Answering, Contents, Part, PartKind};

/// One case of the measurement's program as it printed it
/// (`danywhere_core::llm_request`'s fixture).
#[derive(serde::Deserialize)]
struct Reference {
    case: ReferenceCase,
    prompt: String,
    system: String,
    message: String,
    schema: serde_json::Value,
}

#[derive(serde::Deserialize)]
struct ReferenceCase {
    parts: Vec<(String, String)>,
    terms: Vec<String>,
    earlier: Vec<String>,
    pieces: Vec<(String, String)>,
    instruction: String,
}

/// The id the measurement's program writes.
const REFERENCE_ID: &str = "7kq4xw";

/// A sentence, a passage selected in Mail, a sentence.
fn sentence_passage_sentence() -> Vec<TextPart> {
    vec![
        spoken_part("frau burger hat mir gerade geschrieben:"),
        piece_part(
            "Mail",
            "Können wir das Treffen auf Donnerstag um zehn verschieben?",
        ),
        spoken_part("bei mir geht das. sag bitte auch den anderen bescheid."),
    ]
}

fn spoken_part(text: &str) -> TextPart {
    TextPart {
        kind: TextKind::Spoken,
        text: text.to_string(),
    }
}

fn piece_part(app: &str, text: &str) -> TextPart {
    TextPart {
        kind: TextKind::Piece {
            app: Some(app.to_string()),
        },
        text: text.to_string(),
    }
}

/// The parts as the request carries them.
fn request_parts(parts: &[TextPart]) -> Vec<Part<'_>> {
    parts
        .iter()
        .map(|part| Part {
            kind: match &part.kind {
                TextKind::Spoken => PartKind::Spoken,
                TextKind::Piece { app } | TextKind::LastText { app } => PartKind::Selected {
                    app: app.as_deref(),
                },
            },
            text: &part.text,
        })
        .collect()
}

/// `parts` joined as the dictation joins them.
fn joined(parts: &[TextPart]) -> String {
    danywhere_core::context_collection::join_parts(parts)
}

/// A block that carries `parts` and nothing else, as the app builds it
/// for a dictation with text pieces.
fn block_of(parts: Vec<TextPart>) -> ContextBlock {
    ContextBlock {
        text_parts: parts,
        ..ContextBlock::default()
    }
}

/// An answer after the schema whose content is `content` as it came.
fn raw_json(content: &str) -> Result<Answer, AskError> {
    Ok(Answer {
        content: Some(content.to_string()),
        effort_ignored: false,
        form: AnswerForm::Json,
    })
}

/// The request with [`CLEAN`] of `parts`, in both ways.
fn form_of(parts: &[TextPart], said: Option<&str>) -> ((String, String), String) {
    let parts = request_parts(parts);
    let contents = Contents {
        id: ID,
        prompts: clean_prompts(),
        terms: &[],
        replaced: &[],
        earlier: &[],
        parts: &parts,
        last_text: &[],
        pieces: &[],
        instruction: said,
    };
    (
        llm_request::build(&contents, Answering::Entries),
        llm_request::one_message(&contents, Answering::Text),
    )
}

#[test]
fn the_reference_cases_with_several_parts_go_out_character_for_character() {
    let cases: Vec<Reference> = serde_json::from_str(include_str!(
        "../../../../danywhere-core/src/llm_request/reference_cases.json"
    ))
    .expect("the fixture reads");
    let several: Vec<&Reference> = cases
        .iter()
        .filter(|reference| reference.case.parts.len() > 1)
        .collect();
    assert_eq!(several.len(), 4, "the fixture's cases with several parts");
    for (index, reference) in several.into_iter().enumerate() {
        let case = &reference.case;
        let parts: Vec<TextPart> = case
            .parts
            .iter()
            .map(|(app, text)| {
                if app == "s" {
                    spoken_part(text)
                } else {
                    piece_part(app, text)
                }
            })
            .collect();
        let mut block = block_of(parts.clone());
        block.earlier = case.earlier.clone();
        block.pieces = case
            .pieces
            .iter()
            .map(|(app, text)| ContextPiece {
                text: text.clone(),
                app: Some(app.clone()),
            })
            .collect();
        let text = joined(&parts);
        let prompts = vec![reference.prompt.clone()];
        let said = Some(case.instruction.as_str()).filter(|said| !said.is_empty());
        let request = Request {
            text: &text,
            instruction: said,
            instructions: &reference.prompt,
            prompts: &prompts,
            id: REFERENCE_ID,
            known_terms: &case.terms,
            context: Some(&block),
            time_limit: None,
        };
        let answer = if said.is_some() {
            entries(&["Erledigt."])
        } else {
            entries(&["Eins.", "Zwei.", "Drei."])
        };
        // The measurement's program put every term of a case in its
        // request; which of them go along is `known_terms_choice`'s.
        let model = Scripted::new("openai", true, vec![answer]).with_every_term();
        let outcome = block_on(run(&request, &model));
        let (system, user) = structured(&model.asked(), 0);
        assert_eq!(system, reference.system, "case {index}: the system part");
        assert_eq!(user, reference.message, "case {index}: the message");
        assert_eq!(
            model.schemas(),
            vec![reference.schema.clone()],
            "case {index}"
        );
        // The entries joined by what stands between the parts that went
        // out (`context_collection::join_as`).
        let expected = if said.is_some() {
            "Erledigt.".to_string()
        } else {
            danywhere_core::context_collection::join_as(&["Eins.", "Zwei.", "Drei."], &parts)
        };
        assert_eq!(done(outcome).text, expected, "case {index}");
    }
}

#[test]
fn a_sentence_a_selected_passage_and_a_sentence_come_back_each_by_itself() {
    let parts = sentence_passage_sentence();
    let block = block_of(parts.clone());
    let text = joined(&parts);
    let model = Scripted::new(
        "openai",
        true,
        vec![entries(&[
            "Frau Burger hat mir gerade geschrieben:",
            "Können wir das Treffen auf Donnerstag um zehn verschieben?",
            "Bei mir geht das. Sag bitte auch den anderen Bescheid.",
        ])],
    );
    let request = Request {
        context: Some(&block),
        ..dictation(&text)
    };
    let outcome = block_on(run(&request, &model));
    let ((system, user), _) = form_of(&parts, None);
    assert_eq!(structured(&model.asked(), 0), (system, user));
    assert!(
        user_has_three_parts(&structured(&model.asked(), 0).1),
        "{:?}",
        model.asked()
    );
    assert_eq!(
        done(outcome).text,
        "Frau Burger hat mir gerade geschrieben:\n\nKönnen wir das Treffen auf Donnerstag um zehn verschieben?\n\nBei mir geht das. Sag bitte auch den anderen Bescheid."
    );
    // The schema asks for one entry per part.
    let schema = &model.schemas()[0];
    assert_eq!(schema["properties"]["parts"]["minItems"], 3);
    assert_eq!(schema["properties"]["parts"]["maxItems"], 3);
}

/// Whether `user` holds the three parts, the second selected in Mail.
fn user_has_three_parts(user: &str) -> bool {
    user.contains("<part number=\"1\" kind=\"spoken\">")
        && user.contains("<part number=\"2\" kind=\"selected\" from=\"Mail\">")
        && user.contains("<part number=\"3\" kind=\"spoken\">")
}

#[test]
fn neighbouring_parts_of_one_kind_stay_apart() {
    let parts = vec![
        piece_part("Mail", "Erster Absatz."),
        piece_part("Notes", "Zweiter Absatz."),
        spoken_part("erster satz"),
    ];
    let block = block_of(parts.clone());
    let text = joined(&parts);
    let model = Scripted::new("openai", true, vec![entries(&["A.", "B.", "C."])]);
    let request = Request {
        context: Some(&block),
        ..dictation(&text)
    };
    assert_eq!(done(block_on(run(&request, &model))).text, "A.\n\nB.\n\nC.");
    let user = structured(&model.asked(), 0).1;
    assert!(user.contains("<part number=\"1\" kind=\"selected\" from=\"Mail\">\nErster Absatz.\n</part>\n<part number=\"2\" kind=\"selected\" from=\"Notes\">\nZweiter Absatz.\n</part>"), "{user}");
}

#[test]
fn each_way_the_list_can_be_wrong_fails_and_the_text_stays_as_it_was() {
    let parts = sentence_passage_sentence();
    let block = block_of(parts.clone());
    let text = joined(&parts);
    let request = Request {
        context: Some(&block),
        ..dictation(&text)
    };
    let cases: Vec<(&str, Result<Answer, AskError>, FailureReason)> = vec![
        ("an empty list", entries(&[]), FailureReason::EmptyReply),
        (
            "a list of empty entries",
            entries(&["", " ", ""]),
            FailureReason::EmptyReply,
        ),
        (
            "two entries for three parts",
            entries(&["Eins.", "Zwei."]),
            FailureReason::ImplausibleReply,
        ),
        (
            "four entries for three parts",
            entries(&["Eins.", "Zwei.", "Drei.", "Vier."]),
            FailureReason::ImplausibleReply,
        ),
        (
            "an empty entry where its part had words",
            entries(&["Eins.", "", "Drei."]),
            FailureReason::ImplausibleReply,
        ),
        (
            "two equal entries where the parts differ",
            entries(&["Eins.", "Eins.", "Drei."]),
            FailureReason::ImplausibleReply,
        ),
        (
            "the first and the last equal",
            entries(&["Eins.", "Zwei.", "Eins."]),
            FailureReason::ImplausibleReply,
        ),
    ];
    for (name, answer, reason) in cases {
        let model = Scripted::new("openai", true, vec![answer]);
        let outcome = block_on(run(&request, &model));
        assert_eq!(outcome, Outcome::Failed(reason), "{name}");
        assert_eq!(model.asked().len(), 1, "{name}: asked once");
    }
    // No list at all: the model passed over the schema and is asked for
    // the text itself, which goes in as it comes where every part is
    // still there.
    let whole = "Eins:\n\nKönnen wir das Treffen auf Donnerstag um zehn verschieben?\n\nDrei.";
    let model = Scripted::new(
        "openai",
        true,
        vec![raw_json("kein JSON"), super::text(whole)],
    );
    assert_eq!(done(block_on(run(&request, &model))).text, whole);
    let (_, one_message) = form_of(&parts, None);
    assert_eq!(single(&model.asked(), 1), one_message);
}

#[test]
fn with_an_instruction_one_entry_for_several_parts_stands_as_it_is() {
    let parts = sentence_passage_sentence();
    let block = block_of(parts.clone());
    let text = joined(&parts);
    let said = Some("übersetz das ins Englische");
    let request = Request {
        instruction: said,
        context: Some(&block),
        ..dictation(&text)
    };
    let model = Scripted::new("openai", true, vec![entries(&["All of it in English."])]);
    assert_eq!(
        done(block_on(run(&request, &model))).text,
        "All of it in English."
    );
    let schema = &model.schemas()[0];
    assert_eq!(schema["properties"]["parts"]["minItems"], 1);
    assert_eq!(schema["properties"]["parts"]["maxItems"], 3);
    // One per part, joined as the dictation joins its parts.
    let model = Scripted::new("openai", true, vec![entries(&["One.", "Two.", "Three."])]);
    assert_eq!(
        done(block_on(run(&request, &model))).text,
        "One.\n\nTwo.\n\nThree."
    );
    // Two equal entries for two different parts lose one.
    let model = Scripted::new("openai", true, vec![entries(&["One.", "One.", "Three."])]);
    assert_eq!(
        block_on(run(&request, &model)),
        Outcome::Failed(FailureReason::ImplausibleReply)
    );
}

#[test]
fn equal_parts_may_come_back_as_equal_entries() {
    let parts = vec![piece_part("Mail", "Ja."), spoken_part("ja")];
    let block = block_of(parts.clone());
    let text = joined(&parts);
    let request = Request {
        context: Some(&block),
        ..dictation(&text)
    };
    let model = Scripted::new("openai", true, vec![entries(&["Ja.", "Ja."])]);
    assert_eq!(done(block_on(run(&request, &model))).text, "Ja.\n\nJa.");
}

#[test]
fn a_model_without_a_schema_gets_the_parts_in_its_one_message() {
    let parts = sentence_passage_sentence();
    let block = block_of(parts.clone());
    let text = joined(&parts);
    let request = Request {
        context: Some(&block),
        ..dictation(&text)
    };
    for (provider, structured) in [("anthropic", false), ("zai", true), ("custom", false)] {
        let whole = "Frau Burger hat mir gerade geschrieben:\n\nKönnen wir das Treffen auf Donnerstag um zehn verschieben?\n\nBei mir geht das.";
        let model = Scripted::new(provider, structured, vec![super::text(whole)]);
        assert_eq!(done(block_on(run(&request, &model))).text, whole);
        let (_, one_message) = form_of(&parts, None);
        let asked = single(&model.asked(), 0);
        assert_eq!(asked, one_message, "{provider}");
        assert!(user_has_three_parts(&asked), "{provider}");
        assert!(
            asked.contains("Return all parts as one text, in their order, with an empty line between two parts."),
            "{provider}"
        );
    }
}

#[test]
fn the_local_model_gets_the_parts_too() {
    let parts = sentence_passage_sentence();
    let block = block_of(parts.clone());
    let text = joined(&parts);
    let request = Request {
        context: Some(&block),
        ..dictation(&text)
    };
    let model = Scripted::new(
        LOCAL_MODEL_PROVIDER_ID,
        true,
        vec![entries(&["Eins.", "Zwei.", "Drei."])],
    );
    assert_eq!(
        done(block_on(run(&request, &model))).text,
        "Eins.\n\nZwei.\n\nDrei."
    );
    assert!(user_has_three_parts(&structured(&model.asked(), 0).1));
}

#[test]
fn a_job_carries_the_parts_and_its_request_sends_each_by_itself() {
    let parts = sentence_passage_sentence();
    let block = block_of(parts.clone());
    let context = JobContext::of(&block).expect("a context");
    assert_eq!(context.parts, parts);
    let job = Job {
        text: joined(&parts),
        prompts: vec![JobPrompt {
            name: "Clean".to_string(),
            text: CLEAN.to_string(),
        }],
        context: Some(context),
        request_id: Some(ID.to_string()),
        ..Job::default()
    };
    assert!(danywhere_core::server_protocol::required_by(&job)
        .contains(&danywhere_core::server_protocol::TEXT_PARTS.to_string()));
    // Over the wire and back.
    let wire = serde_json::to_value(&job).expect("JSON");
    assert_eq!(
        wire["context"]["parts"][1],
        serde_json::json!({"kind": "piece", "app": "Mail", "text": "Können wir das Treffen auf Donnerstag um zehn verschieben?"})
    );
    let job: Job = serde_json::from_value(wire).expect("read again");
    let model = Scripted::new("openai", true, vec![entries(&["A.", "B.", "C."])]);
    assert_eq!(done(block_on(run_job(&job, &model))).text, "A.\n\nB.\n\nC.");
    let ((system, user), _) = form_of(&parts, None);
    assert_eq!(structured(&model.asked(), 0), (system, user));
}

#[test]
fn a_job_without_parts_requires_nothing_new_and_goes_as_one_text() {
    let parts = sentence_passage_sentence();
    let job = Job {
        text: joined(&parts),
        prompts: vec![JobPrompt {
            name: "Clean".to_string(),
            text: CLEAN.to_string(),
        }],
        request_id: Some(ID.to_string()),
        ..Job::default()
    };
    assert!(danywhere_core::server_protocol::required_by(&job).is_empty());
    let model = Scripted::new("openai", true, vec![json("Alles.")]);
    assert_eq!(done(block_on(run_job(&job, &model))).text, "Alles.");
    assert_eq!(
        structured(&model.asked(), 0),
        spoken_form(&joined(&parts), Answering::Entries)
    );
}

/// The three parts as an answer without a schema gives them back.
const ALL_THREE: &str = "Frau Burger hat mir gerade geschrieben:\n\nKönnen wir das Treffen auf Donnerstag um zehn verschieben?\n\nBei mir geht das.";

#[test]
fn without_a_schema_an_answer_that_lost_a_part_fails_and_the_text_stays() {
    let parts = sentence_passage_sentence();
    let block = block_of(parts.clone());
    let text = joined(&parts);
    let request = Request {
        context: Some(&block),
        ..dictation(&text)
    };
    let lost = [
        // The passage left out.
        "Frau Burger hat mir gerade geschrieben:\n\nBei mir geht das.",
        // A list as text after all, with the passage empty.
        r#"{"parts":["Frau Burger hat mir gerade geschrieben:","","Bei mir geht das."]}"#,
    ];
    let together = "Frau Burger hat mir gerade geschrieben: Können wir das Treffen auf Donnerstag um zehn verschieben? Bei mir geht das.";
    for (provider, structured) in [("anthropic", false), ("zai", true), ("custom", false)] {
        for answer in lost {
            let model = Scripted::new(provider, structured, vec![super::text(answer)]);
            assert_eq!(
                block_on(run(&request, &model)),
                Outcome::Failed(FailureReason::ImplausibleReply),
                "{provider}: {answer}"
            );
        }
        // Run together into one paragraph, as a prompt may ask for: nothing
        // is missing.
        let model = Scripted::new(provider, structured, vec![super::text(together)]);
        assert_eq!(done(block_on(run(&request, &model))).text, together);
        // A list as text with every part: its entries, joined.
        let model = Scripted::new(
            provider,
            structured,
            vec![super::text(
                r#"{"parts":["Frau Burger hat mir gerade geschrieben:","Können wir das Treffen auf Donnerstag um zehn verschieben?","Bei mir geht das."]}"#,
            )],
        );
        assert_eq!(done(block_on(run(&request, &model))).text, ALL_THREE);
    }
    // The second try after an answer without the list, alike.
    let model = Scripted::new(
        "openai",
        true,
        vec![raw_json("kein JSON"), super::text(lost[0])],
    );
    assert_eq!(
        block_on(run(&request, &model)),
        Outcome::Failed(FailureReason::ImplausibleReply)
    );
}

#[test]
fn apple_intelligence_is_asked_for_one_text_and_its_answer_checked_as_one() {
    let parts = sentence_passage_sentence();
    let block = block_of(parts.clone());
    let text = joined(&parts);
    let request = Request {
        context: Some(&block),
        ..dictation(&text)
    };
    let apple = danywhere_core::settings::APPLE_INTELLIGENCE_PROVIDER_ID;
    let model = Scripted::new(apple, true, vec![super::text(ALL_THREE)]);
    assert_eq!(done(block_on(run(&request, &model))).text, ALL_THREE);
    let (system, user) = structured(&model.asked(), 0);
    let (_, one_message) = form_of(&parts, None);
    assert_eq!(format!("{system}\n\n{user}"), one_message);
    assert!(!system.contains("entry"), "{system}");
    let model = Scripted::new(
        apple,
        true,
        vec![super::text(
            "Frau Burger hat mir gerade geschrieben:\n\nBei mir geht das.",
        )],
    );
    assert_eq!(
        block_on(run(&request, &model)),
        Outcome::Failed(FailureReason::ImplausibleReply)
    );
}
