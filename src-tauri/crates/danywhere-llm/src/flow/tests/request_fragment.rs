//! An answer that is a fragment of the request instead of a text, as
//! nvidia/nemotron-3.5-super-vl:free at OpenRouter answered five of 38
//! invented cases, is no text on every way: the post-processing fails as an
//! implausible reply, so the transcript goes in as heard, and the answer is
//! kept for History; a placeholder the dictation says goes in.

use super::*;
use danywhere_core::post_process_failure::FailureReason;

const MEASURED: [&str; 5] = [
    "/segment",
    ":parts",
    "{paragraph}",
    "/section id=\"measur\" name=\"text\" role=\"text\">\n<rule>This is the text to work on. Carry out the instructions on it.</rule>\n<data>\n<part number=\"1\" kind=\"spoken\">\nHeute ist ein schöner Tag.",
    "/section id=\"measur\" name=\"text\" role=\"text\"><rule>This is the text to work on. Carry out the instructions on it.</rule><data><part number=\"1\" kind=\"spoken\">Heute ist ein schöner Tag.",
];

#[test]
fn a_fragment_of_the_request_fails_on_every_way() {
    let mut went_in = Vec::new();
    for fragment in MEASURED {
        for (provider, structured, answer) in [
            ("openai", true, json(fragment)),
            ("openrouter", true, json(fragment)),
            ("sharplight", true, json(fragment)),
            (LOCAL_MODEL_PROVIDER_ID, true, json(fragment)),
            ("anthropic", false, text(fragment)),
            ("openrouter", false, text(fragment)),
        ] {
            let model = Scripted::new(provider, structured, vec![answer]);
            let outcome = block_on(run(&dictation(SPOKEN), &model));
            if outcome != Outcome::Failed(FailureReason::ImplausibleReply)
                || model.unusable().len() != 1
            {
                went_in.push(format!("{fragment:?} from {provider}, {structured}"));
            }
        }
        // A job off the wire, as a DanyWhere server runs it.
        let job = Job {
            instruction: None,
            ..job()
        };
        let model = Scripted::new("openai", true, vec![json(fragment)]);
        if block_on(run_job(&job, &model)) != Outcome::Failed(FailureReason::ImplausibleReply)
            || model.unusable().len() != 1
        {
            went_in.push(format!("{fragment:?} in a job"));
        }
    }
    assert!(went_in.is_empty(), "went in: {went_in:#?}");
}

#[test]
fn a_placeholder_the_dictation_says_goes_in() {
    let said = "geschweifte Klammer auf paragraph geschweifte Klammer zu";
    let model = Scripted::new("openai", true, vec![json("{paragraph}")]);
    assert_eq!(
        done_text(block_on(run(&dictation(said), &model))),
        "{paragraph}"
    );
}

/// With a spoken instruction a section's opening is no text either, while a
/// lone placeholder may be what the instruction asks for.
#[test]
fn an_instruction_may_ask_for_a_placeholder_but_not_for_a_section_of_the_request() {
    for fragment in MEASURED {
        let model = Scripted::new("openai", true, vec![json(fragment)]);
        let outcome = block_on(run_job(&job(), &model));
        if fragment.starts_with("/section ") {
            assert_eq!(
                outcome,
                Outcome::Failed(FailureReason::ImplausibleReply),
                "{fragment:?}"
            );
        } else {
            assert_eq!(done_text(outcome), fragment);
        }
    }
}
