//! Every request with earlier dictations says that numbers aren't matched
//! to them, on every way alike and once, and none without them does.

use super::*;

/// The sentence of the fixed form's rule (`llm_request`).
const IN_THE_FORM: &str = "Numbers, amounts, dates and identifiers are the exception: never change one to match them, since a similar one there is usually a different thing.";
/// The same in the block of a prompt with `${output}`
/// (`dictation_context::build_context_block`).
const IN_THE_BLOCK: &str = "Numbers, amounts, dates and identifiers are the exception: never change one to match the context, since a similar one there is usually a different thing.";
/// How both begin.
const BEGINNING: &str = "Numbers, amounts, dates and identifiers are the exception";

const EARLIER: &str = "Die Bestellung 4711-B ging heute raus.";
const SAID: &str = "Die Bestellung 4171-B ist noch nicht verschickt.";
const PLACEHOLDER: &str = "Fix this: ${output}";

/// The text of a request, its system part and its message together.
fn text_of(asked: &Asked) -> String {
    match asked {
        Asked::Structured { system, user, .. } => format!("{system}\n{user}"),
        Asked::Single { message, .. } => message.clone(),
    }
}

/// Every request `job` makes of `provider`, the one after a refused schema
/// among them, handed over by the app itself and as a job off the wire.
fn requests(provider: &'static str, structured: bool, prompt: &str, earlier: bool) -> Vec<String> {
    let texts = if earlier {
        vec![EARLIER.to_string()]
    } else {
        Vec::new()
    };
    let block = context_from_parts(&texts, &[], prompt);
    let prompts = vec![prompt.to_string()];
    let request = Request {
        text: SAID,
        instruction: None,
        instructions: prompt,
        prompts: &prompts,
        id: ID,
        known_terms: &[],
        context: block.as_ref(),
        time_limit: None,
    };
    let job = Job {
        text: SAID.to_string(),
        instruction: None,
        prompts: vec![JobPrompt {
            name: "Clean".to_string(),
            text: prompt.to_string(),
        }],
        known_terms: Vec::new(),
        context: block.as_ref().and_then(JobContext::of),
        ..job()
    };
    // A refused schema has the request asked once more as one message.
    let answers = || {
        if structured {
            vec![
                Err(AskError::Failed(FailureReason::Status(400))),
                text(SAID),
            ]
        } else {
            vec![text(SAID)]
        }
    };
    let of_the_app = Scripted::new(provider, structured, answers());
    let _ = block_on(run(&request, &of_the_app));
    let off_the_wire = Scripted::new(provider, structured, answers());
    let _ = block_on(run_job(&job, &off_the_wire));
    let asked: Vec<String> = of_the_app
        .asked()
        .iter()
        .chain(&off_the_wire.asked())
        .map(text_of)
        .collect();
    let each = if structured { 2 } else { 1 };
    assert_eq!(asked.len(), 2 * each, "{provider}");
    asked
}

const WAYS: [(&str, bool); 6] = [
    ("openai", true),
    ("openrouter", true),
    (LOCAL_MODEL_PROVIDER_ID, true),
    ("sharplight", true),
    ("anthropic", false),
    ("custom", false),
];

#[test]
fn every_way_keeps_numbers_as_dictated_beside_earlier_dictations() {
    for (provider, structured) in WAYS {
        for (prompt, sentence) in [
            ("Correct the punctuation.", IN_THE_FORM),
            (PLACEHOLDER, IN_THE_BLOCK),
        ] {
            for asked in requests(provider, structured, prompt, true) {
                assert!(asked.contains(EARLIER), "{provider}: {asked}");
                assert_eq!(asked.matches(sentence).count(), 1, "{provider}: {asked}");
                assert_eq!(asked.matches(BEGINNING).count(), 1, "{provider}: {asked}");
            }
        }
    }
}

#[test]
fn no_way_speaks_of_numbers_without_earlier_dictations() {
    for (provider, structured) in WAYS {
        for prompt in ["Correct the punctuation.", PLACEHOLDER] {
            for asked in requests(provider, structured, prompt, false) {
                assert!(!asked.contains(BEGINNING), "{provider}: {asked}");
            }
        }
    }
}
