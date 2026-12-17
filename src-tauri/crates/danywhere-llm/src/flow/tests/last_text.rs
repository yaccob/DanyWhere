//! The text pieces worked on last (`PartKind::LastText`), which a spoken
//! instruction alone takes along: the section `last_text` on every way,
//! the provider's, a model without a schema, a job to a server and a
//! prompt with `${output}`; beside new text they are a part as before.

use super::*;
use danywhere_core::context_collection::{PartKind as TextKind, TextPart};
use danywhere_core::llm_request::{Answering, Contents, Part};

const MAIL: &str = "Hallo Anna, kannst du am Freitag um 10 Uhr?";
const LIST: &str = "Brot, Milch, Eier";
const SAID: &str = "schreib eine höfliche Absage";
const LETTER: &str = "Liebe Frau Berger, leider kann ich nicht.";

fn last(app: &str, text: &str) -> TextPart {
    TextPart {
        kind: TextKind::LastText {
            app: Some(app.to_string()),
        },
        text: text.to_string(),
    }
}

fn two() -> Vec<TextPart> {
    vec![last("Mail", MAIL), last("Notes", LIST)]
}

fn block_of(parts: Vec<TextPart>) -> ContextBlock {
    ContextBlock {
        text_parts: parts,
        ..ContextBlock::default()
    }
}

/// The request `llm_request` builds for the text worked on last `parts`
/// and the instruction [`SAID`].
fn expected(parts: &[TextPart], answering: Answering) -> (String, String) {
    expected_with(parts, &[], answering)
}

/// [`expected`] with the word lists' terms `terms`.
fn expected_with(parts: &[TextPart], terms: &[String], answering: Answering) -> (String, String) {
    let last: Vec<Part<'_>> = parts.iter().map(TextPart::for_request).collect();
    llm_request::build(
        &Contents {
            id: ID,
            prompts: clean_prompts(),
            terms,
            replaced: &[],
            earlier: &[],
            parts: &[],
            last_text: &last,
            pieces: &[],
            instruction: Some(SAID),
        },
        answering,
    )
}

#[test]
fn an_instruction_alone_sends_the_text_worked_on_last_as_its_own_section() {
    let parts = two();
    let block = block_of(parts.clone());
    let text = danywhere_core::context_collection::join_parts(&parts);
    let request = Request {
        instruction: Some(SAID),
        context: Some(&block),
        ..dictation(&text)
    };
    // A letter of its own: one entry for two pieces stands.
    let model = Scripted::new("openai", true, vec![entries(&[LETTER])]);
    assert_eq!(done(block_on(run(&request, &model))).text, LETTER);
    let (system, user) = structured(&model.asked(), 0);
    assert_eq!((system, user.clone()), expected(&parts, Answering::Entries));
    assert!(
        user.contains("name=\"last_text\" role=\"reference\""),
        "{user}"
    );
    assert!(!user.contains("name=\"text\""), "{user}");
    assert!(
        user.contains(&format!(
            "<part number=\"2\" kind=\"selected\" from=\"Notes\">\n{LIST}\n</part>"
        )),
        "{user}"
    );
    // At most one entry per piece.
    assert_eq!(model.schemas()[0]["properties"]["parts"]["maxItems"], 2);

    // A model without a schema: the same in one message.
    let model = Scripted::new("anthropic", false, vec![super::text(LETTER)]);
    assert_eq!(done(block_on(run(&request, &model))).text, LETTER);
    let (system, user) = expected(&parts, Answering::Text);
    assert_eq!(single(&model.asked(), 0), format!("{system}\n\n{user}"));
}

/// Without an instruction they are the text, as any text piece.
#[test]
fn without_an_instruction_they_are_the_text() {
    let parts = vec![last("Mail", MAIL)];
    let block = block_of(parts.clone());
    let request = Request {
        context: Some(&block),
        ..dictation(MAIL)
    };
    let model = Scripted::new("openai", true, vec![entries(&[MAIL])]);
    block_on(run(&request, &model));
    let (_, user) = structured(&model.asked(), 0);
    assert!(user.contains("name=\"text\" role=\"text\""), "{user}");
    assert!(!user.contains("last_text"), "{user}");
}

#[test]
fn a_job_carries_them_and_requires_a_server_that_knows_them() {
    let parts = two();
    let block = block_of(parts.clone());
    let context = JobContext::of(&block).expect("a context");
    let job = Job {
        text: danywhere_core::context_collection::join_parts(&parts),
        instruction: Some(SAID.to_string()),
        prompts: vec![JobPrompt {
            name: "Clean".to_string(),
            text: CLEAN.to_string(),
        }],
        context: Some(context.clone()),
        request_id: Some(ID.to_string()),
        ..Job::default()
    };
    let requires = danywhere_core::server_protocol::required_by(&job);
    assert!(requires.contains(&danywhere_core::server_protocol::LAST_TEXT.to_string()));
    let wire = serde_json::to_value(&job).expect("JSON");
    assert_eq!(
        wire["context"]["parts"][0],
        serde_json::json!({"kind": "last_text", "app": "Mail", "text": MAIL})
    );
    let job: Job = serde_json::from_value(wire).expect("read again");
    let model = Scripted::new("openai", true, vec![entries(&[LETTER])]);
    assert_eq!(done(block_on(run_job(&job, &model))).text, LETTER);
    assert_eq!(
        structured(&model.asked(), 0),
        expected(&parts, Answering::Entries)
    );

    // For a server that doesn't know them: ordinary text pieces, as
    // before, and nothing new required.
    let older = Job {
        context: Some(context.without_last_text()),
        ..job
    };
    assert!(!danywhere_core::server_protocol::required_by(&older)
        .contains(&danywhere_core::server_protocol::LAST_TEXT.to_string()));
    let wire = serde_json::to_value(&older).expect("JSON");
    assert_eq!(wire["context"]["parts"][0]["kind"], "piece");
}

/// A prompt with `${output}`: the same sentences in the transcript's
/// place, never the pieces as the dictation.
#[test]
fn a_prompt_with_the_placeholder_gets_the_same_sentences() {
    const OWN: &str = "Fix this: ${output}";
    let parts = two();
    let block = block_of(parts.clone());
    let text = danywhere_core::context_collection::join_parts(&parts);
    let own = vec![OWN.to_string()];
    let request = Request {
        instructions: OWN,
        prompts: &own,
        instruction: Some(SAID),
        context: Some(&block),
        ..dictation(&text)
    };
    let model = Scripted::new("openai", false, vec![super::text(LETTER)]);
    assert_eq!(done(block_on(run(&request, &model))).text, LETTER);
    let message = single(&model.asked(), 0);
    let last: Vec<Part<'_>> = parts.iter().map(TextPart::for_request).collect();
    let in_own_form = llm_request::last_text_in_own_form(&last);
    assert!(
        message.starts_with(&format!("Fix this: {in_own_form}")),
        "{message}"
    );
    assert!(!message.contains(&text), "{message}");
}

/// The word lists' terms near the text worked on last go along, as those
/// near a dictation do (`known_terms_choice`), on the provider's way and
/// in a job off the wire; terms near nothing stay out.
#[test]
fn the_terms_near_the_text_worked_on_last_go_along() {
    const MISHEARD_MAIL: &str = "Hallo Anna, die Rechnung von dani where kam heute.";
    let terms: Vec<String> = ["DanyWhere", "Velmora"]
        .iter()
        .map(|term| term.to_string())
        .collect();
    let near = ["DanyWhere".to_string()];
    let parts = vec![last("Mail", MISHEARD_MAIL)];
    let block = block_of(parts.clone());
    let text = danywhere_core::context_collection::join_parts(&parts);
    let request = Request {
        instruction: Some(SAID),
        context: Some(&block),
        known_terms: &terms,
        ..dictation(&text)
    };
    let model = Scripted::new("openai", true, vec![entries(&[LETTER])]);
    done(block_on(run(&request, &model)));
    let (system, user) = structured(&model.asked(), 0);
    assert!(system.contains("<data>\nDanyWhere\n</data>"), "{system}");
    assert_eq!(
        (system, user),
        expected_with(&parts, &near, Answering::Entries)
    );

    let job = Job {
        text,
        instruction: Some(SAID.to_string()),
        prompts: vec![JobPrompt {
            name: "Clean".to_string(),
            text: CLEAN.to_string(),
        }],
        context: JobContext::of(&block),
        known_terms: terms.clone(),
        request_id: Some(ID.to_string()),
        ..Job::default()
    };
    let model = Scripted::new("openai", true, vec![entries(&[LETTER])]);
    done(block_on(run_job(&job, &model)));
    assert_eq!(
        structured(&model.asked(), 0),
        expected_with(&parts, &near, Answering::Entries)
    );
}
