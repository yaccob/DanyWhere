//! DanyWhere: a model that corrects itself in the text it gives back (a
//! sentence with a word as heard, its thoughts in English, the sentence
//! once more with a known term) gives no text to insert, on every way
//! through the flow: a list, an answer without a schema, a prompt with
//! `${output}` with and without its schema, a job off the wire. A
//! person's own correction, translated or not, goes in as it came back.
//! Every text here is made up.

use super::*;

/// The dictation, with a word that sounds like [`TERM`].
const HEARD: &str = "wir stellen das neue modul auf kubernetis um";

/// The word list's term near [`HEARD`].
const TERM: &str = "Kubernetes";

/// What a model gave back in the measurement's form, made up.
const SELF_CORRECTED: &str = "Wir stellen das neue Modul auf Kubernetis um. Hmm, wait: the known term is Kubernetes, so it should be spelled that way. Wir stellen das neue Modul auf Kubernetes um.";

fn terms() -> Vec<String> {
    vec![TERM.to_string()]
}

/// Whether the answer failed as one that is no text, and was kept for
/// History; else the way's name, for the test's list of what went wrong.
fn turned_down(way: &str, outcome: Outcome, model: &Scripted, answer: &str) -> Option<String> {
    let kept = model.unusable();
    let failed = matches!(outcome, Outcome::Failed(FailureReason::ImplausibleReply));
    (!(failed && kept.len() == 1 && kept[0].contains(answer)))
        .then(|| format!("{way}: {outcome:?}"))
}

#[test]
fn a_model_correcting_itself_gives_no_text_on_every_way() {
    let terms = terms();
    let request = Request {
        known_terms: &terms,
        ..dictation(HEARD)
    };
    let mut passed = Vec::new();
    // A list's entry.
    let model = Scripted::new("openai", true, vec![json(SELF_CORRECTED)]);
    passed.extend(turned_down(
        "list",
        block_on(run(&request, &model)),
        &model,
        SELF_CORRECTED,
    ));
    // The known term went along: the model was asked with it.
    assert!(format!("{:?}", model.asked()).contains(TERM));
    // One message, without a schema.
    let model = Scripted::new("anthropic", true, vec![text(SELF_CORRECTED)]);
    passed.extend(turned_down(
        "text",
        block_on(run(&request, &model)),
        &model,
        SELF_CORRECTED,
    ));
    // A prompt with `${output}`, with its schema and as one message.
    let prompts = vec!["Fix this: ${output}".to_string()];
    let own_form = Request {
        instructions: "Fix this: ${output}",
        prompts: &prompts,
        ..request
    };
    let model = Scripted::new("openai", true, vec![json_field(SELF_CORRECTED)]);
    passed.extend(turned_down(
        "own form, schema",
        block_on(run(&own_form, &model)),
        &model,
        SELF_CORRECTED,
    ));
    let model = Scripted::new("openai", false, vec![text(SELF_CORRECTED)]);
    passed.extend(turned_down(
        "own form, one message",
        block_on(run(&own_form, &model)),
        &model,
        SELF_CORRECTED,
    ));
    // A job off the wire, as a server and the local model run it.
    let job = Job {
        text: HEARD.to_string(),
        instruction: None,
        known_terms: terms.clone(),
        context: None,
        ..job()
    };
    for provider in [LOCAL_MODEL_PROVIDER_ID, "openai"] {
        let model = Scripted::new(provider, true, vec![json(SELF_CORRECTED)]);
        let way = format!("job, {provider}");
        passed.extend(turned_down(
            &way,
            block_on(run_job(&job, &model)),
            &model,
            SELF_CORRECTED,
        ));
    }
    assert!(
        passed.is_empty(),
        "{} of 6 ways let it in: {passed:#?}",
        passed.len()
    );
}

/// A dictation in which the person corrects themselves, the prompt it
/// goes with, and the right answer, which goes in as it is.
struct Kept {
    heard: &'static str,
    prompt: &'static str,
    answer: &'static str,
}

const KEPT: [Kept; 8] = [
    // The review's case: German, translated into English, with "correct".
    Kept {
        heard: "wir treffen uns am montag nein warte das stimmt nicht wir treffen uns am dienstag",
        prompt: "Translate the text into English.",
        answer: "We meet on Monday. No, wait, that's not correct: we meet on Tuesday.",
    },
    // German with "mistake" and "should be", translated.
    Kept {
        heard: "der bericht kommt am freitag moment das war ein fehler der bericht kommt am donnerstag",
        prompt: "Translate the text into English.",
        answer: "The report comes on Friday. Wait, that was a mistake, it should be Thursday: the report comes on Thursday.",
    },
    // French, translated, and as it is.
    Kept {
        heard: "je viens lundi non attends je me suis trompé je viens mardi",
        prompt: "Translate the text into English.",
        answer: "I'm coming on Monday. No, wait, I made a mistake, let me correct that: I'm coming on Tuesday.",
    },
    Kept {
        heard: "je viens lundi non attends je me suis trompé je viens mardi",
        prompt: "Correct the punctuation.",
        answer: "Je viens lundi. Non, attends, je me suis trompé : je viens mardi.",
    },
    // Spanish, translated, and as it is.
    Kept {
        heard: "llego el lunes no espera eso no es correcto llego el martes",
        prompt: "Translate the text into English.",
        answer: "I arrive on Monday. Hmm, wait, that's not correct, I should say: I arrive on Tuesday.",
    },
    Kept {
        heard: "llego el lunes no espera eso no es correcto llego el martes",
        prompt: "Correct the punctuation.",
        answer: "Llego el lunes. No, espera, eso no es correcto: llego el martes.",
    },
    // English as it is, and the person's correction of a word list's term
    // that the dictation holds.
    Kept {
        heard: "i will send it on monday actually wait i wrote that wrong i will send it on tuesday",
        prompt: "Correct the punctuation.",
        answer: "I will send it on Monday. Actually, wait, I wrote that wrong: I will send it on Tuesday.",
    },
    Kept {
        heard: "we run it on kubernetis hmm wait the term is kubernetes we run it on kubernetes",
        prompt: "Correct the punctuation.",
        answer: "We run it on Kubernetis. Hmm, wait: the term is Kubernetes. We run it on Kubernetes.",
    },
];

#[test]
fn a_person_s_own_correction_goes_in_translated_or_not() {
    let terms = terms();
    let mut dropped = Vec::new();
    let mut came_back = |way: &str, kept: &Kept, outcome: Outcome| {
        let text = match outcome {
            Outcome::Done(done) => Some(done.text),
            _ => None,
        };
        if text.as_deref() != Some(kept.answer) {
            dropped.push(format!("{way}: {}", kept.answer));
        }
    };
    for kept in &KEPT {
        let prompts = vec![kept.prompt.to_string()];
        let request = Request {
            known_terms: &terms,
            instructions: kept.prompt,
            prompts: &prompts,
            ..dictation(kept.heard)
        };
        let model = Scripted::new("openai", true, vec![json(kept.answer)]);
        came_back("list", kept, block_on(run(&request, &model)));
        let model = Scripted::new("anthropic", true, vec![text(kept.answer)]);
        came_back("text", kept, block_on(run(&request, &model)));
        // A prompt with `${output}` that says the same.
        let own = format!("{} ${{output}}", kept.prompt);
        let own_prompts = vec![own.clone()];
        let own_form = Request {
            instructions: &own,
            prompts: &own_prompts,
            ..request
        };
        let model = Scripted::new("openai", false, vec![text(kept.answer)]);
        came_back("own form", kept, block_on(run(&own_form, &model)));
    }
    assert!(
        dropped.is_empty(),
        "{} of {} turned down: {dropped:#?}",
        dropped.len(),
        KEPT.len() * 3
    );
}
