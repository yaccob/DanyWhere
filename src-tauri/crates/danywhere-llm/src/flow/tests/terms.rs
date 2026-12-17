//! Which of the word lists' terms go along (`known_terms_choice`), on
//! every way through the flow: the request with a schema, the one
//! message, a prompt with `${output}`, a job off the wire (a server, the
//! local model), and the warm-up, which reads no term ahead.

use super::*;
use danywhere_core::llm_request::{Answering, Contents, Part, PartKind};

const BEST_SIGN: &str = "kannst du bitte die zahlung bei best sign bestätigen";
const MISHEARD: &str = "die rechnung von dani where und felmora kam heute";

fn list() -> Vec<String> {
    ["BeThLi", "DanyWhere", "Velmora", "Nimbo"]
        .iter()
        .map(|term| term.to_string())
        .collect()
}

/// The fixed form of the dictation `text` with [`CLEAN`] and `terms`.
fn form(
    text: &str,
    terms: &[String],
    instruction: Option<&str>,
    answering: Answering,
) -> (String, String) {
    let parts = [Part {
        kind: PartKind::Spoken,
        text,
    }];
    llm_request::build(
        &Contents {
            id: ID,
            prompts: clean_prompts(),
            terms,
            replaced: &[],
            earlier: &[],
            parts: &parts,
            last_text: &[],
            pieces: &[],
            instruction,
        },
        answering,
    )
}

#[test]
fn a_right_name_that_only_looks_like_a_term_goes_out_as_without_a_word_list() {
    let terms = list();
    let request = Request {
        known_terms: &terms,
        ..dictation(BEST_SIGN)
    };
    // With a schema, byte for byte the request without a word list.
    let model = Scripted::new("openai", true, vec![json(WRITTEN)]);
    done(block_on(run(&request, &model)));
    let (system, user) = structured(&model.asked(), 0);
    assert_eq!(
        (system.clone(), user),
        form(BEST_SIGN, &[], None, Answering::Entries)
    );
    assert!(!system.contains("known_terms"), "{system}");
    // As one message, the same.
    let model = Scripted::new("zai", true, vec![text(WRITTEN)]);
    done(block_on(run(&request, &model)));
    let (system, user) = form(BEST_SIGN, &[], None, Answering::Text);
    assert_eq!(single(&model.asked(), 0), format!("{system}\n\n{user}"));
}

#[test]
fn only_the_terms_near_the_text_go_along() {
    let terms = list();
    let request = Request {
        known_terms: &terms,
        ..dictation(MISHEARD)
    };
    let model = Scripted::new("openai", true, vec![json(WRITTEN)]);
    done(block_on(run(&request, &model)));
    let near = ["DanyWhere".to_string(), "Velmora".to_string()];
    assert_eq!(
        structured(&model.asked(), 0),
        form(MISHEARD, &near, None, Answering::Entries)
    );
}

#[test]
fn a_term_the_spoken_instruction_names_goes_along() {
    let terms = list();
    let instruction = "unterschreib mit grüßen von nimbo";
    let request = Request {
        known_terms: &terms,
        instruction: Some(instruction),
        ..dictation(BEST_SIGN)
    };
    let model = Scripted::new("openai", true, vec![json(WRITTEN)]);
    done(block_on(run(&request, &model)));
    let (system, user) = structured(&model.asked(), 0);
    let nimbo = ["Nimbo".to_string()];
    assert_eq!(
        (system, user),
        form(BEST_SIGN, &nimbo, Some(instruction), Answering::Entries)
    );
}

#[test]
fn a_job_off_the_wire_carries_only_the_terms_near_its_text() {
    for provider in [LOCAL_MODEL_PROVIDER_ID, "sharplight", "openai"] {
        let job = Job {
            text: MISHEARD.to_string(),
            instruction: None,
            known_terms: list(),
            ..job()
        };
        let system = system_of(&job, provider);
        assert!(
            system.contains("<data>\nDanyWhere\nVelmora\n</data>"),
            "{provider}: {system}"
        );
        let job = Job {
            text: BEST_SIGN.to_string(),
            ..job
        };
        let system = system_of(&job, provider);
        assert!(!system.contains("known_terms"), "{provider}: {system}");
    }
}

#[test]
fn a_prompt_with_the_placeholder_carries_only_the_terms_near_its_text() {
    let terms = list();
    let prompts = vec!["Fix this: ${output}".to_string()];
    for (text, near) in [(MISHEARD, true), (BEST_SIGN, false)] {
        let request = Request {
            known_terms: &terms,
            instructions: "Fix this: ${output}",
            prompts: &prompts,
            ..dictation(text)
        };
        let model = Scripted::new("openai", true, vec![json_field(WRITTEN)]);
        done(block_on(run(&request, &model)));
        let asked = format!("{:?}", model.asked());
        assert_eq!(asked.contains("known_terms"), near, "{asked}");
        assert_eq!(asked.contains("DanyWhere\\nVelmora"), near, "{asked}");
        assert!(!asked.contains("BeThLi"), "{asked}");
        assert!(!asked.contains("Nimbo"), "{asked}");
    }
}

#[test]
fn the_warm_up_reads_no_term_ahead() {
    let asked = Job {
        instruction: None,
        text: MISHEARD.to_string(),
        known_terms: list(),
        ..job()
    };
    let start = warm_up_system(&before_its_dictation(&asked)).expect("a start to read");
    assert!(!start.contains("known_terms"), "{start}");
    for provider in [LOCAL_MODEL_PROVIDER_ID, "openai"] {
        let system = system_of(&asked, provider);
        assert!(system.starts_with(&start), "{provider}: {system}");
        assert!(system.contains("known_terms"), "{provider}: {system}");
    }
}

/// The selection an old entry kept, which its redo sends as its last
/// piece: a term that stands only in it goes along where an instruction
/// alone reworks it, as for a text piece; as context, like any piece of
/// context, it brings none.
#[test]
fn a_term_in_a_kept_selection_an_instruction_reworks_goes_along() {
    use danywhere_core::collected_context::ContextPiece;
    use danywhere_core::dictation_context::{ContextBlock, KeptSelection};
    use danywhere_core::text_selection::SelectionUse;
    let terms = list();
    let block = |used| ContextBlock {
        pieces: vec![ContextPiece {
            text: MISHEARD.to_string(),
            app: Some("Mail".to_string()),
        }],
        kept_selection: Some(KeptSelection {
            text: MISHEARD.to_string(),
            used,
        }),
        ..ContextBlock::default()
    };
    let reworked = block(SelectionUse::Rework);
    let request = Request {
        known_terms: &terms,
        instruction: Some("mach das höflicher"),
        context: Some(&reworked),
        ..dictation("")
    };
    let model = Scripted::new("openai", true, vec![json(WRITTEN)]);
    done(block_on(run(&request, &model)));
    let (system, _) = structured(&model.asked(), 0);
    assert!(
        system.contains("<data>\nDanyWhere\nVelmora\n</data>"),
        "{system}"
    );
    // As context beside a dictation that names none of them: none.
    let as_context = block(SelectionUse::Context);
    let request = Request {
        known_terms: &terms,
        context: Some(&as_context),
        ..dictation(BEST_SIGN)
    };
    let model = Scripted::new("openai", true, vec![json(WRITTEN)]);
    done(block_on(run(&request, &model)));
    let (system, _) = structured(&model.asked(), 0);
    assert!(!system.contains("known_terms"), "{system}");
}
