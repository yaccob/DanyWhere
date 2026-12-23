//! What the prompt editor says goes along with a prompt
//! (`danywhere_core::prompt_along`) is what a request carries: each part's
//! words stand in what the model is asked, and beside them and the
//! profile's prompts nothing else does, for the fixed form and for a prompt
//! with `${output}`, without and with a spoken instruction. Every name is
//! invented.

use super::*;
use danywhere_core::append_text::KeyPlatform;
use danywhere_core::collected_context::ContextPiece;
use danywhere_core::profile_layers::Scope;
use danywhere_core::prompt_along::{along_in_scope, Along, AlongKind, Collected, Placeholders};
use danywhere_core::settings::{
    get_default_settings_for, AppSettings, KeyboardImplementation, SystemFacts,
    APPLE_INTELLIGENCE_PROVIDER_ID, LOCAL_MODEL_PROVIDER_ID,
};

const DICTATED: &str = "Frau Slabinger trifft Herrn Wosniak";
const EARLIER: &str = "Das Treffen ist im Mai";
const PIECE: &str = "Mit freundlichen Grüßen, Bartosz Vozniak";
const SAID: &str = "mach es kürzer";

/// A new installation on macOS with one term in its word lists.
fn settings() -> AppSettings {
    let mut settings = get_default_settings_for(&SystemFacts {
        platform: Some(KeyPlatform::Macos),
        ..SystemFacts::default()
    });
    settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
    settings.custom_words = vec!["Zlabinger".to_string()];
    settings.default_values = Some(danywhere_core::profiles::ProfileValues::from_settings(
        &settings,
    ));
    settings.post_process_request_id = ID.to_string();
    settings
}

/// What the editor names for `prompt`, with a dictation's own texts in the
/// placeholders' place.
fn named(prompt: &str) -> Along {
    named_in(&settings(), prompt)
}

/// [`named`] with `settings` for the profile's.
fn named_in(settings: &AppSettings, prompt: &str) -> Along {
    along_in_scope(
        settings,
        &Scope::Defaults,
        prompt,
        &Placeholders {
            dictation: DICTATED.to_string(),
            earlier: EARLIER.to_string(),
            piece: PIECE.to_string(),
            text_piece: String::new(),
            name: "Vozniak".to_string(),
            app: "Mail".to_string(),
            instruction: SAID.to_string(),
        },
        Collected {
            context: true,
            ..Collected::default()
        },
        KeyPlatform::Macos,
    )
}

/// The system part and the message the model gets for the same dictation.
fn asked(prompt: &str, instruction: Option<&str>) -> (String, String) {
    let mut block = context_from_parts(&[EARLIER.to_string()], &[], prompt).unwrap();
    block.pieces = vec![ContextPiece {
        text: PIECE.to_string(),
        app: Some("Mail".to_string()),
    }];
    let answer = if prompt.contains("${output}") {
        json_field(WRITTEN)
    } else {
        json(WRITTEN)
    };
    let model = Scripted::new("openai", true, vec![answer]);
    done(block_on(run(
        &Request {
            text: DICTATED,
            instruction,
            instructions: prompt,
            prompts: &[prompt.to_string()],
            id: ID,
            known_terms: &["Zlabinger".to_string()],
            context: Some(&block),
            time_limit: None,
        },
        &model,
    )));
    structured(&model.asked(), 0)
}

fn words(along: &Along, kind: AlongKind) -> &str {
    &along
        .parts
        .iter()
        .find(|part| part.kind == kind)
        .unwrap_or_else(|| panic!("{kind:?} isn't named: {along:?}"))
        .words
}

#[test]
fn a_request_carries_the_parts_named_word_for_word_and_nothing_else() {
    let along = named("Fix it.");
    let (system, user) = asked("Fix it.", None);
    let mut rest = format!("{system}\n\n{user}");
    for kind in [
        AlongKind::Introduction,
        AlongKind::EarlierDictations,
        AlongKind::Dictation,
        AlongKind::Pieces,
    ] {
        let words = words(&along, kind);
        assert!(rest.contains(words), "{kind:?}: {words}\n---\n{rest}");
        rest = rest.replacen(words, "", 1);
    }
    // A dictation near a term and near a name of a piece has both in one
    // section: the terms' words with the name as one line more.
    let both = words(&along, AlongKind::Terms).replace("\n</data>", "\nVozniak\n</data>");
    assert!(rest.contains(&both), "{both}\n---\n{rest}");
    rest = rest.replacen(&both, "", 1);
    assert!(words(&along, AlongKind::PieceNames).contains("<data>\nVozniak\n</data>"));
    // Left is the prompt's own section alone.
    let rest = rest.trim();
    assert!(
        rest.starts_with(&format!("<section id=\"{ID}\" name=\"instructions\"")),
        "{rest}"
    );
    assert_eq!(rest.matches("<section ").count(), 1, "{rest}");
}

#[test]
fn a_spoken_instruction_goes_as_named() {
    let along = named("Fix it.");
    let (system, user) = asked("Fix it.", Some(SAID));
    let (in_system, in_message) = words(&along, AlongKind::Instruction)
        .split_once("</section>\n\n")
        .expect("two sections");
    assert!(
        system.ends_with(&format!("{in_system}</section>")),
        "{system}"
    );
    assert!(user.ends_with(in_message), "{user}");
}

#[test]
fn a_prompt_with_the_placeholder_carries_the_parts_named_and_nothing_else() {
    const PROMPT: &str = "Clean this up: ${output}";
    let along = named(PROMPT);
    let (system, user) = asked(PROMPT, Some(SAID));
    let mut rest = format!("{system}\n\n{user}");
    let both =
        words(&along, AlongKind::Terms).replace("\n</known_terms>", "\nVozniak\n</known_terms>");
    let (explained, pieces) = words(&along, AlongKind::Pieces)
        .split_once("\n\n<collected_context>")
        .expect("the explanation, then the pieces");
    let pieces = format!("<collected_context>{pieces}");
    for words in [
        both.as_str(),
        words(&along, AlongKind::EarlierDictations),
        explained,
        pieces.as_str(),
        words(&along, AlongKind::Instruction),
        words(&along, AlongKind::Dictation),
    ] {
        assert!(rest.contains(words), "{words}\n---\n{rest}");
        rest = rest.replacen(words, "", 1);
    }
    assert_eq!(rest.trim(), "Clean this up:");
}

/// The model of this computer and Apple Intelligence among them, by the
/// answer each takes.
#[test]
fn every_provider_is_asked_with_the_introduction_and_the_text_named_for_it() {
    let providers = get_default_settings_for(&SystemFacts {
        platform: Some(KeyPlatform::Macos),
        apple_intelligence: true,
        local_model: Some("model".to_string()),
        ..SystemFacts::default()
    })
    .post_process_providers;
    for id in [LOCAL_MODEL_PROVIDER_ID, APPLE_INTELLIGENCE_PROVIDER_ID] {
        assert!(providers.iter().any(|provider| provider.id == id), "{id}");
    }
    for provider in &providers {
        let mut settings = settings();
        settings.post_process_providers = providers.clone();
        settings.post_process_provider_id = provider.id.clone();
        settings.default_values = Some(danywhere_core::profiles::ProfileValues::from_settings(
            &settings,
        ));
        let along = named_in(&settings, "Fix it.");
        let model = Scripted::new(
            Box::leak(provider.id.clone().into_boxed_str()),
            danywhere_core::claude_at_openrouter::takes_schema(provider, "model"),
            vec![text(WRITTEN)],
        );
        block_on(run(
            &Request {
                text: DICTATED,
                instruction: None,
                instructions: "Fix it.",
                prompts: &["Fix it.".to_string()],
                id: ID,
                known_terms: &[],
                context: None,
                time_limit: None,
            },
            &model,
        ));
        let asked = match &model.asked()[0] {
            Asked::Structured { system, user, .. } => format!("{system}\n\n{user}"),
            Asked::Single { message, .. } => message.clone(),
        };
        // Without pieces the introduction says nothing of a name among them.
        let plain = along_in_scope(
            &settings,
            &Scope::Defaults,
            "Fix it.",
            &Placeholders {
                dictation: DICTATED.to_string(),
                earlier: EARLIER.to_string(),
                piece: PIECE.to_string(),
                text_piece: String::new(),
                name: String::new(),
                app: String::new(),
                instruction: SAID.to_string(),
            },
            Collected::default(),
            KeyPlatform::Macos,
        );
        for (which, along) in [("with a piece", &along), ("without", &plain)] {
            for kind in [AlongKind::Introduction, AlongKind::Dictation] {
                let words = words(along, kind);
                assert!(
                    asked.contains(words),
                    "{} {which} {kind:?}: {words}\n---\n{asked}",
                    provider.id
                );
            }
        }
    }
}
