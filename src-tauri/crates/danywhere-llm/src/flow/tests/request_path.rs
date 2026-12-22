//! An answer that is only a path into the request's sections ("/part",
//! "/sections/measur/data/part/1", as nvidia/nemotron-3.5-super-vl:free at
//! OpenRouter answered two of 16 invented cases) is no text on every way:
//! a schema's entry, a text without a schema, DanyWhere's own model, a
//! Sharplight server's chat model and a job off the wire. The flow fails
//! the post-processing as an implausible reply, so the transcript goes in
//! as heard, and keeps the answer for History; a path the dictation holds
//! goes in.

use super::*;
use danywhere_core::post_process_failure::FailureReason;

const MEASURED: [&str; 2] = ["/part", "/sections/measur/data/part/1"];

#[test]
fn a_path_into_the_request_fails_on_every_way() {
    for path in MEASURED {
        for (provider, structured, answer) in [
            ("openai", true, json(path)),
            ("openrouter", true, json(path)),
            ("sharplight", true, json(path)),
            (LOCAL_MODEL_PROVIDER_ID, true, json(path)),
            ("anthropic", false, text(path)),
            ("openrouter", false, text(path)),
        ] {
            let model = Scripted::new(provider, structured, vec![answer]);
            assert_eq!(
                block_on(run(&dictation(SPOKEN), &model)),
                Outcome::Failed(FailureReason::ImplausibleReply),
                "{path:?} from {provider}"
            );
            assert_eq!(model.unusable().len(), 1, "{path:?} from {provider}");
        }
        // A job off the wire, as a DanyWhere server runs it.
        let model = Scripted::new("openai", true, vec![json(path)]);
        assert_eq!(
            block_on(run_job(&job(), &model)),
            Outcome::Failed(FailureReason::ImplausibleReply),
            "{path:?} in a job"
        );
        assert_eq!(model.unusable().len(), 1, "{path:?} in a job");
    }
}

#[test]
fn a_path_the_dictation_holds_goes_in() {
    let said = "leg die Datei unter /part ab";
    let model = Scripted::new("openai", true, vec![json("/part")]);
    assert_eq!(done_text(block_on(run(&dictation(said), &model))), "/part");
    let model = Scripted::new("openai", true, vec![json("/home/jakob/notes")]);
    assert_eq!(
        done_text(block_on(run(&dictation(SPOKEN), &model))),
        "/home/jakob/notes"
    );
}
