//! A dictation does what the transition it ended through says, where others
//! stand for the same end: also where that transition's state records the text
//! or the spoken instruction, and only the command from outside ends so in a
//! state of the text alone.

use super::*;
use crate::workflow::stored::taken::testing::{
    exit, followed, held, picture, release, states, two_states, END, HOLD,
};
use crate::workflow::{Action, On, Origin};

const PROMPT: &str = "polite";

fn settings() -> AppSettings {
    let mut settings = crate::settings::get_default_settings();
    settings.post_process_mode = crate::settings::PostProcessMode::Always;
    settings
        .post_process_prompts
        .push(crate::settings::LLMPrompt {
            id: PROMPT.to_string(),
            name: "Polite".to_string(),
            prompt: "Make it polite.".to_string(),
        });
    held(settings, PROMPT)
}

/// The end of a dictation in the defaults of `settings` through `taken`.
fn ended(settings: &AppSettings, taken: Option<&str>) -> DictationSnapshot {
    let inputs = SnapshotInputs {
        stored: settings,
        own_profile: None,
        end: &EndChoice::Held(HOLD.to_string()),
        binding_id: "hold_key:hold",
        transcribed_with_end_values: false,
        streaming: false,
        session: 1,
        cancel_generation: 0,
        collected: &crate::context_collection::NoCollection,
        recording_began_ms: 0,
    };
    build_followed_spoken(inputs, Some(&followed(settings)), false, taken)
}

#[test]
fn a_release_that_only_inserts_asks_nobody_where_a_command_ends_the_same_way() {
    let settings = settings();
    let release = release(&settings);
    // The command ends as F8's release does, in another state, and asks a
    // language model there.
    let made = followed(&settings).kept.made.clone();
    let asks = |exit: &&crate::workflow::Exit| {
        exit.on == On::Command
            && exit.from != release.from
            && made.origins.get(&exit.id) == made.origins.get(&release.id)
            && exit
                .steps
                .iter()
                .any(|step| step.action == Action::PostProcess)
    };
    let command = made.workflow.exits.iter().find(asks);
    let command = command.unwrap_or_else(|| panic!("no command ends so:\n{}", picture(&settings)));
    let end = EndChoice::Held(HOLD.to_string());
    assert_eq!(made.origins.get(&release.id), Some(&Origin::Ends(end)));

    let let_go = ended(&settings, Some(&release.id));
    assert_eq!(let_go.carried.as_deref(), Some(release.steps.as_slice()));
    assert!(!let_go.post_process, "the text went to a language model");
    // The command itself goes on to do as F9 does, the key the page shows.
    let by_command = ended(&settings, Some(&command.id));
    assert!(by_command.post_process);
    assert_eq!(by_command.taken.prompt_id.as_deref(), Some(PROMPT));
}

#[test]
fn it_counts_too_where_the_dictation_ends_in_another_profile_with_the_same_workflow() {
    // The recording began in the defaults and ends in a profile that follows
    // their workflow: F9 out of the first state goes with the instruction.
    let mut stored = crate::settings::get_default_settings();
    stored.post_process_mode = crate::settings::PostProcessMode::WithInstructionKey;
    let stored = two_states(stored, true);
    let values = ProfileValues::from_settings(&stored);
    let (first, _) = states(&stored);
    let taken = exit(&stored, first, On::Press, "f9");
    let inputs = SnapshotInputs {
        stored: &stored,
        own_profile: Some(crate::app_profiles::DictationProfile {
            id: "mail".to_string(),
            values,
        }),
        end: &EndChoice::Key(END.to_string()),
        binding_id: "start_key:start",
        transcribed_with_end_values: false,
        streaming: false,
        session: 1,
        cancel_generation: 0,
        collected: &crate::context_collection::NoCollection,
        recording_began_ms: 0,
    };
    let snapshot = build_followed_spoken(inputs, Some(&followed(&stored)), true, Some(&taken.id))
        .with_spoken_instruction(false);
    assert!(snapshot.post_process, "the instruction is lost");
    assert_eq!(snapshot.carried.as_deref(), Some(taken.steps.as_slice()));
}
