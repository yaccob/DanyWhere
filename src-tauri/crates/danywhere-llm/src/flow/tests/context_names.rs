//! The names of the collected context near what was heard go along as
//! known terms (`known_terms_choice::from_context`), on every way through
//! the flow, and the rule that told the model to take names from the
//! context is gone. Every name is invented.

use super::*;
use danywhere_core::collected_context::ContextPiece;
use danywhere_core::context_collection::{PartKind as TextPartKind, TextPart};
use danywhere_core::dictation_context::ContextBlock;
use danywhere_core::llm_request::{Answering, Contents, Part, PartKind};

const PIECE: &str = "Die Unterlagen für das Projekt schickt Ludmila Cvetkova aus dem Büro in Graz.";
const MISHEARD: &str = "bitte ruf frau zwetkowa morgen an";
const OTHER_NAME: &str = "ich habe mit ludmila zwettler gesprochen";
/// The sentence of the rule that is gone, in both forms of the request.
const GONE_RULE: &str = "sounds like a name or term in a piece";

fn pieces() -> Vec<ContextPiece> {
    vec![ContextPiece {
        text: PIECE.to_string(),
        app: Some("Mail".to_string()),
    }]
}

fn block() -> ContextBlock {
    ContextBlock {
        pieces: pieces(),
        ..ContextBlock::default()
    }
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|name| name.to_string()).collect()
}

/// The fixed form of the dictation `text` with [`CLEAN`], `terms` and the
/// piece.
fn form(text: &str, terms: &[String], answering: Answering) -> (String, String) {
    let parts = [Part {
        kind: PartKind::Spoken,
        text,
    }];
    let pieces = pieces();
    llm_request::build(
        &Contents {
            id: ID,
            prompts: clean_prompts(),
            terms,
            replaced: &[],
            earlier: &[],
            parts: &parts,
            last_text: &[],
            pieces: &pieces,
            instruction: None,
        },
        answering,
    )
}

/// The section `known_terms` of a request, if it has one.
fn terms_section(request: &str) -> Option<String> {
    let start = request.find(" name=\"known_terms\"")?;
    let start = request[..start].rfind("<section ")?;
    let end = request[start..].find("</section>")? + start;
    Some(request[start..end].to_string())
}

#[test]
fn a_misheard_name_of_the_context_goes_as_a_known_term_in_both_forms() {
    let block = block();
    let request = Request {
        context: Some(&block),
        ..dictation(MISHEARD)
    };
    let model = Scripted::new("openai", true, vec![json(WRITTEN)]);
    done(block_on(run(&request, &model)));
    let cvetkova = names(&["Cvetkova"]);
    assert_eq!(
        structured(&model.asked(), 0),
        form(MISHEARD, &cvetkova, Answering::Entries)
    );
    let model = Scripted::new("zai", true, vec![text(WRITTEN)]);
    done(block_on(run(&request, &model)));
    let (system, user) = form(MISHEARD, &cvetkova, Answering::Text);
    assert_eq!(single(&model.asked(), 0), format!("{system}\n\n{user}"));
}

#[test]
fn another_name_that_is_not_close_goes_not() {
    let block = block();
    let request = Request {
        context: Some(&block),
        ..dictation(OTHER_NAME)
    };
    let model = Scripted::new("openai", true, vec![json(WRITTEN)]);
    done(block_on(run(&request, &model)));
    let (system, user) = structured(&model.asked(), 0);
    assert_eq!(
        (system.clone(), user),
        form(OTHER_NAME, &[], Answering::Entries)
    );
    assert!(terms_section(&system).is_none(), "{system}");
}

#[test]
fn the_rule_to_take_names_from_the_context_is_gone_from_every_form() {
    let block = block();
    let request = Request {
        context: Some(&block),
        ..dictation(MISHEARD)
    };
    let model = Scripted::new("openai", true, vec![json(WRITTEN)]);
    done(block_on(run(&request, &model)));
    let asked = format!("{:?}", model.asked());
    assert!(asked.contains("Ludmila Cvetkova"), "{asked}");
    assert!(!asked.contains(GONE_RULE), "{asked}");
    let model = Scripted::new("zai", true, vec![text(WRITTEN)]);
    done(block_on(run(&request, &model)));
    let asked = format!("{:?}", model.asked());
    assert!(!asked.contains(GONE_RULE), "{asked}");
    // A prompt with `${output}`, in its own form.
    let prompts = vec!["Fix this: ${output}".to_string()];
    let request = Request {
        instructions: "Fix this: ${output}",
        prompts: &prompts,
        ..request
    };
    for structured in [true, false] {
        let model = Scripted::new("openai", structured, vec![json_field(WRITTEN)]);
        done(block_on(run(&request, &model)));
        let asked = format!("{:?}", model.asked());
        assert!(asked.contains("Ludmila Cvetkova"), "{asked}");
        assert!(!asked.contains(GONE_RULE), "{asked}");
    }
}

#[test]
fn every_way_builds_the_same_section_of_known_terms() {
    // The app's own way, with the provider.
    let block = block();
    let request = Request {
        context: Some(&block),
        ..dictation(MISHEARD)
    };
    let model = Scripted::new("openai", true, vec![json(WRITTEN)]);
    done(block_on(run(&request, &model)));
    let (system, _) = structured(&model.asked(), 0);
    let section = terms_section(&system).expect("a section of known terms");
    assert!(section.contains("<data>\nCvetkova\n</data>"), "{section}");
    // A job off the wire: a DanyWhere server, the local model, a
    // Sharplight server's chat model and a provider it hands on to.
    for provider in [LOCAL_MODEL_PROVIDER_ID, "sharplight", "openai", "anthropic"] {
        let job = Job {
            text: MISHEARD.to_string(),
            instruction: None,
            known_terms: Vec::new(),
            context: Some(JobContext {
                parts: Vec::new(),
                earlier: Vec::new(),
                word_replacements: Vec::new(),
                pieces: pieces(),
                older_selection: None,
            }),
            ..job()
        };
        let structured = provider != "anthropic";
        let model = Scripted::new(
            provider,
            structured,
            vec![if structured {
                json(WRITTEN)
            } else {
                text(WRITTEN)
            }],
        );
        done(block_on(run_job(&job, &model)));
        let asked = match &model.asked()[0] {
            Asked::Structured { system, .. } => system.clone(),
            Asked::Single { message, .. } => message.clone(),
        };
        assert_eq!(
            terms_section(&asked).as_deref(),
            Some(section.as_str()),
            "{provider}: {asked}"
        );
    }
}

#[test]
fn a_prompt_with_the_placeholder_carries_the_name() {
    let block = block();
    let prompts = vec!["Fix this: ${output}".to_string()];
    for (text, near) in [(MISHEARD, true), (OTHER_NAME, false)] {
        let request = Request {
            instructions: "Fix this: ${output}",
            prompts: &prompts,
            context: Some(&block),
            ..dictation(text)
        };
        let model = Scripted::new("openai", true, vec![json_field(WRITTEN)]);
        done(block_on(run(&request, &model)));
        let asked = format!("{:?}", model.asked());
        assert_eq!(asked.contains("known_terms"), near, "{asked}");
        assert_eq!(asked.contains("Cvetkova\\n"), near, "{asked}");
    }
}

#[test]
fn a_spoken_instruction_carries_the_name_it_names() {
    let block = block();
    // An instruction alone, on the context.
    let request = Request {
        instruction: Some("antworte frau zwetkowa höflich"),
        context: Some(&block),
        ..dictation("")
    };
    let model = Scripted::new("openai", true, vec![json(WRITTEN)]);
    done(block_on(run(&request, &model)));
    let (system, _) = structured(&model.asked(), 0);
    let section = terms_section(&system).expect("a section of known terms");
    assert!(section.contains("<data>\nCvetkova\n</data>"), "{section}");
    // And beside a dictation.
    let request = Request {
        instruction: Some("schreib das förmlich"),
        context: Some(&block),
        ..dictation(MISHEARD)
    };
    let model = Scripted::new("openai", true, vec![json(WRITTEN)]);
    done(block_on(run(&request, &model)));
    let (system, user) = structured(&model.asked(), 0);
    let section = terms_section(&system).expect("a section of known terms");
    assert!(section.contains("<data>\nCvetkova\n</data>"), "{section}");
    assert!(!system.contains(GONE_RULE) && !user.contains(GONE_RULE));
}

#[test]
fn a_selected_text_part_brings_no_name_of_the_context() {
    let mut block = block();
    block.text_parts = vec![
        TextPart {
            kind: TextPartKind::Spoken,
            text: "danke".to_string(),
        },
        TextPart {
            kind: TextPartKind::Piece {
                app: Some("Mail".to_string()),
            },
            text: "Frau Zwetkowa schreibt morgen".to_string(),
        },
    ];
    let request = Request {
        context: Some(&block),
        ..dictation("danke\n\nFrau Zwetkowa schreibt morgen")
    };
    let model = Scripted::new(
        "openai",
        true,
        vec![entries(&["Danke.", "Frau Zwetkowa schreibt morgen"])],
    );
    done(block_on(run(&request, &model)));
    let (system, _) = structured(&model.asked(), 0);
    assert!(terms_section(&system).is_none(), "{system}");
}

#[test]
fn a_word_list_term_and_a_name_of_the_context_go_together_and_once() {
    let block = block();
    let terms = names(&["Velmora", "Cvetkova", "Nimbo"]);
    let text = "die rechnung von felmora an frau zwetkowa";
    let request = Request {
        known_terms: &terms,
        context: Some(&block),
        ..dictation(text)
    };
    let model = Scripted::new("openai", true, vec![json(WRITTEN)]);
    done(block_on(run(&request, &model)));
    assert_eq!(
        structured(&model.asked(), 0),
        form(text, &names(&["Velmora", "Cvetkova"]), Answering::Entries)
    );
    // A name of the context the word lists don't have comes after theirs.
    let terms = names(&["Velmora"]);
    let request = Request {
        known_terms: &terms,
        ..request
    };
    let model = Scripted::new("openai", true, vec![json(WRITTEN)]);
    done(block_on(run(&request, &model)));
    assert_eq!(
        structured(&model.asked(), 0),
        form(text, &names(&["Velmora", "Cvetkova"]), Answering::Entries)
    );
}

#[test]
fn a_text_written_as_a_speech_model_writes_it_takes_the_same_names_on_every_way() {
    // With capital letters, a capital letter beside a name written small,
    // a name heard rightly, and a word that exists in the name's place.
    let block = block();
    for (text, expected) in [
        ("Bitte ruf Frau Zwetkowa morgen an.", names(&["Cvetkova"])),
        (
            "Bitte ruf frau zwetkowa morgen an, I said.",
            names(&["Cvetkova"]),
        ),
        ("Ich habe mit Ludmila Zwettler gesprochen.", Vec::new()),
        ("Ich habe mit Ludmila Cvetkova gesprochen.", Vec::new()),
    ] {
        let request = Request {
            context: Some(&block),
            ..dictation(text)
        };
        let model = Scripted::new("openai", true, vec![json(WRITTEN)]);
        done(block_on(run(&request, &model)));
        assert_eq!(
            structured(&model.asked(), 0),
            form(text, &expected, Answering::Entries),
            "{text}"
        );
        let (system, _) = structured(&model.asked(), 0);
        let section = terms_section(&system);
        // The same section in a job off the wire.
        let job = Job {
            text: text.to_string(),
            instruction: None,
            known_terms: Vec::new(),
            context: Some(JobContext {
                parts: Vec::new(),
                earlier: Vec::new(),
                word_replacements: Vec::new(),
                pieces: pieces(),
                older_selection: None,
            }),
            ..job()
        };
        let model = Scripted::new(LOCAL_MODEL_PROVIDER_ID, true, vec![json(WRITTEN)]);
        done(block_on(run_job(&job, &model)));
        let Asked::Structured { system, .. } = &model.asked()[0] else {
            panic!("a structured request");
        };
        assert_eq!(terms_section(system), section, "{text}");
    }
}

// A name of the context that goes as a known term is written as the known
// terms write it, not as an earlier dictation wrote it: the sentence of
// the earlier dictations says so only then, and is as it was otherwise.

/// An earlier dictation that writes the name as it was misheard.
const EARLIER: &str = "Gestern hat Frau Zwetkowa angerufen.";
/// The sentence of the earlier dictations in the fixed form, as it was and
/// with a name of the context among the known terms.
const NAMES_AS_EARLIER: &str = "write names and technical terms as in them.";
const KNOWN_TERMS_FIRST: &str = "write names and technical terms as in them, except a name among the known terms: write it as listed there.";
/// The same in the block of a prompt with `${output}`.
const NAMES_AS_CONTEXT: &str = "Write names and technical terms as in the context.";
const KNOWN_TERMS_FIRST_IN_CONTEXT: &str = "Write names and technical terms as in the context, except a name among the known terms: write it as listed there.";

/// Whether `asked` has the sentence that puts the known terms first
/// (`first`) and not the old one, or the old one alone.
fn says(asked: &str, old: &str, new: &str, first: bool) -> bool {
    if first {
        asked.contains(new) && !asked.contains(old)
    } else {
        asked.contains(old) && !asked.contains(new)
    }
}

#[test]
fn a_name_of_the_context_is_written_as_known_rather_than_as_earlier() {
    let mut block = block();
    block.earlier = vec![EARLIER.to_string()];
    for (said, first) in [(MISHEARD, true), (OTHER_NAME, false)] {
        let request = Request {
            context: Some(&block),
            ..dictation(said)
        };
        let model = Scripted::new("openai", true, vec![json(WRITTEN)]);
        done(block_on(run(&request, &model)));
        let (system, _) = structured(&model.asked(), 0);
        assert!(
            says(&system, NAMES_AS_EARLIER, KNOWN_TERMS_FIRST, first),
            "{said}: {system}"
        );
        let model = Scripted::new("zai", true, vec![text(WRITTEN)]);
        done(block_on(run(&request, &model)));
        let asked = single(&model.asked(), 0);
        assert!(
            says(&asked, NAMES_AS_EARLIER, KNOWN_TERMS_FIRST, first),
            "{said}: {asked}"
        );
    }
    // The word lists' terms alone leave the sentence as it was.
    let terms = names(&["Cvetkova"]);
    let block = ContextBlock {
        earlier: vec![EARLIER.to_string()],
        ..ContextBlock::default()
    };
    let request = Request {
        known_terms: &terms,
        context: Some(&block),
        ..dictation(MISHEARD)
    };
    let model = Scripted::new("openai", true, vec![json(WRITTEN)]);
    done(block_on(run(&request, &model)));
    let (system, _) = structured(&model.asked(), 0);
    assert!(terms_section(&system).is_some(), "{system}");
    assert!(
        says(&system, NAMES_AS_EARLIER, KNOWN_TERMS_FIRST, false),
        "{system}"
    );
}

#[test]
fn a_prompt_with_the_placeholder_writes_a_name_of_the_context_as_known() {
    let prompts = vec!["Fix this: ${output}".to_string()];
    let mut block = danywhere_core::dictation_context::context_from_parts(
        &[EARLIER.to_string()],
        &[],
        "Fix this: ${output}",
    )
    .expect("a block of earlier dictations");
    block.pieces = pieces();
    for (said, first) in [(MISHEARD, true), (OTHER_NAME, false)] {
        let request = Request {
            instructions: "Fix this: ${output}",
            prompts: &prompts,
            context: Some(&block),
            ..dictation(said)
        };
        for structured in [true, false] {
            let model = Scripted::new("openai", structured, vec![json_field(WRITTEN)]);
            done(block_on(run(&request, &model)));
            let asked = format!("{:?}", model.asked());
            assert!(
                says(
                    &asked,
                    NAMES_AS_CONTEXT,
                    KNOWN_TERMS_FIRST_IN_CONTEXT,
                    first
                ),
                "{said}, {structured}: {asked}"
            );
        }
    }
}

#[test]
fn a_job_off_the_wire_writes_a_name_of_the_context_as_known() {
    for provider in [LOCAL_MODEL_PROVIDER_ID, "sharplight", "openai", "anthropic"] {
        for (said, first) in [(MISHEARD, true), (OTHER_NAME, false)] {
            let job = Job {
                text: said.to_string(),
                instruction: None,
                known_terms: Vec::new(),
                context: Some(JobContext {
                    parts: Vec::new(),
                    earlier: vec![EARLIER.to_string()],
                    word_replacements: Vec::new(),
                    pieces: pieces(),
                    older_selection: None,
                }),
                ..job()
            };
            let structured = provider != "anthropic";
            let model = Scripted::new(
                provider,
                structured,
                vec![if structured {
                    json(WRITTEN)
                } else {
                    text(WRITTEN)
                }],
            );
            done(block_on(run_job(&job, &model)));
            let asked = match &model.asked()[0] {
                Asked::Structured { system, .. } => system.clone(),
                Asked::Single { message, .. } => message.clone(),
            };
            assert!(
                says(&asked, NAMES_AS_EARLIER, KNOWN_TERMS_FIRST, first),
                "{provider}, {said}: {asked}"
            );
        }
    }
}
