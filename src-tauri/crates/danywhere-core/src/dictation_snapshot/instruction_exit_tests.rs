//! A dictation that went on to a spoken instruction ends through an exit
//! out of the instruction's circle: where a person changed that exit, its
//! end runs with that exit's own values, the prompt and what goes along
//! its post-processing step names and its rule for the pieces, not with
//! those of the text recording's exit of the same entry. A workflow the
//! lists make has the entry's values in both, so nothing changes for it.

use std::sync::Arc;

use serde_json::json;

use super::*;
use crate::append_text::KeyPlatform;
use crate::profiles::ensure_profiles;
use crate::settings::PostProcessMode;
use crate::workflow::{Action, Followed, Origin, PiecesOverride, RuleOverride, Step};

/// The factory start shortcut as registered (`start_keys`).
const START: &str = "start_key:start";
/// The end shortcut a press of the first start shortcut ends with.
const PLAIN: &str = "plain";

/// A new installation's settings with the two built-in ends, whose lists
/// make a circle for a spoken instruction (post-processing after an
/// instruction key).
fn stored() -> AppSettings {
    let mut settings = crate::end_keys::with_builtin_ends(crate::settings::get_default_settings());
    settings.post_process_mode = PostProcessMode::WithInstructionKey;
    ensure_profiles(&mut settings);
    settings
}

fn plain() -> EndChoice {
    EndChoice::Key(PLAIN.to_string())
}

/// The workflow the lists of `stored` make, with every exit that stands
/// for [`plain`] out of the instruction's circle changed by `change`, kept
/// for the recording as a changed workflow that runs.
fn changed_after_instruction(
    stored: &AppSettings,
    change: impl Fn(&mut crate::workflow::Exit),
) -> Followed {
    let values = ProfileValues::from_settings(stored);
    let hold_ms = stored.hold_threshold_ms;
    let platform = KeyPlatform::current();
    let library = stored.keyboard_implementation;
    let mut kept = crate::workflow::make(&values, hold_ms, platform, library);
    let mut workflow = crate::workflow::edit::with_origins(&kept.made.workflow, &kept.made);
    let mut changed = 0;
    for exit in &mut workflow.exits {
        let stands_for = kept.made.origins.get(&exit.id) == Some(&Origin::Ends(plain()));
        let in_instruction = exit
            .steps
            .iter()
            .any(|step| step.action == Action::PostProcessWithInstruction);
        if stands_for && in_instruction {
            change(exit);
            changed += 1;
        }
    }
    assert!(
        changed > 0,
        "no exit after an instruction stands for the end"
    );
    let sha = crate::workflow::stored::checksum(&values, hold_ms, platform, library);
    kept.values.workflow = Some(crate::workflow::stored::stored_form(&workflow, &sha, false));
    kept.made.workflow = workflow;
    kept.runs = true;
    Followed {
        layer: stored.active_profile_id.clone(),
        kept: Arc::new(kept),
        ended: None,
    }
}

/// The snapshot of a dictation with `stored` that followed `followed` and
/// ended with [`plain`], after a spoken instruction where `spoken`.
fn ended(stored: &AppSettings, followed: Option<&Followed>, spoken: bool) -> DictationSnapshot {
    let end = plain();
    build_followed_spoken(
        SnapshotInputs {
            stored,
            own_profile: None,
            end: &end,
            binding_id: START,
            transcribed_with_end_values: false,
            streaming: false,
            session: 1,
            cancel_generation: 0,
            collected: &crate::context_collection::NoCollection,
            recording_began_ms: 0,
        },
        followed,
        spoken,
    )
}

/// The exit's post-processing step with the spoken instruction.
fn instruction_step(exit: &mut crate::workflow::Exit) -> &mut Step {
    exit.steps
        .iter_mut()
        .find(|step| step.action == Action::PostProcessWithInstruction)
        .expect("the exit post-processes with the instruction")
}

/// A prompt of the library that isn't the one the lists' exits name.
fn other_prompt(stored: &AppSettings, taken: Option<&str>) -> String {
    stored
        .post_process_prompts
        .iter()
        .map(|prompt| prompt.id.clone())
        .find(|id| Some(id.as_str()) != taken)
        .expect("a prompt in the library")
}

#[test]
fn after_a_spoken_instruction_the_request_names_the_prompt_of_the_instruction_s_exit() {
    let stored = stored();
    let listed = ended(&stored, None, true).with_spoken_instruction(false);
    let prompt = other_prompt(&stored, listed.taken.prompt_id.as_deref());
    let followed = changed_after_instruction(&stored, |exit| {
        instruction_step(exit).prompt_id = Some(prompt.clone());
    });
    let snapshot = ended(&stored, Some(&followed), true).with_spoken_instruction(false);
    assert!(snapshot.post_process);
    assert_eq!(snapshot.taken.prompt_id.as_deref(), Some(prompt.as_str()));
    assert_eq!(snapshot.recorded_end().prompt_id, prompt);
}

#[test]
fn after_a_spoken_instruction_earlier_dictations_go_as_the_instruction_s_exit_says() {
    let stored = stored();
    let listed = ended(&stored, None, true).with_spoken_instruction(false);
    let differs = !listed.with_context;
    let followed = changed_after_instruction(&stored, |exit| {
        instruction_step(exit).earlier_dictations = Some(differs);
    });
    let snapshot = ended(&stored, Some(&followed), true).with_spoken_instruction(false);
    assert!(snapshot.post_process);
    assert_eq!(snapshot.with_context, differs);
}

#[test]
fn after_a_spoken_instruction_the_pieces_follow_the_rule_of_the_instruction_s_exit() {
    let stored = stored();
    let listed = ended(&stored, None, true).with_spoken_instruction(false);
    assert!(listed.text_goes());
    let followed = changed_after_instruction(&stored, |exit| {
        exit.pieces = Some(PiecesOverride {
            text: Some(RuleOverride {
                along: Some(false),
                ..Default::default()
            }),
            ..Default::default()
        });
    });
    let snapshot = ended(&stored, Some(&followed), true).with_spoken_instruction(false);
    assert!(!snapshot.text_goes());
    assert!(!snapshot.taken.pieces.text.along);
}

#[test]
fn after_a_spoken_instruction_the_end_runs_with_the_own_values_of_the_instruction_s_exit() {
    let stored = stored();
    let own = stored.post_process_timeout_secs + 7;
    let followed = changed_after_instruction(&stored, |exit| {
        instruction_step(exit)
            .values
            .insert("post_process_timeout_secs".to_string(), json!(own));
    });
    let snapshot = ended(&stored, Some(&followed), true).with_spoken_instruction(false);
    assert_eq!(snapshot.values.post_process_timeout_secs, own);
    assert_eq!(snapshot.settings.post_process_timeout_secs, own);
}

#[test]
fn an_instruction_from_rest_that_becomes_an_ordinary_dictation_keeps_its_exit_s_rule() {
    // The instruction's exit lost its post-processing and leaves the text
    // pieces behind: the ordinary dictation the recording becomes
    // (`instruction::at_the_end`) does as that exit says.
    let stored = stored();
    let followed = changed_after_instruction(&stored, |exit| {
        exit.steps
            .retain(|step| step.action != Action::PostProcessWithInstruction);
        exit.pieces = Some(PiecesOverride {
            text: Some(RuleOverride {
                along: Some(false),
                ..Default::default()
            }),
            ..Default::default()
        });
    });
    let snapshot = ended(&stored, Some(&followed), true);
    let steps = snapshot
        .carried_after_instruction
        .clone()
        .expect("the instruction's exit is changed");
    let ordinary = snapshot.as_ordinary_at(steps);
    assert!(!ordinary.post_process);
    assert!(!ordinary.text_goes());
}

#[test]
fn without_a_spoken_instruction_the_text_exit_s_values_count() {
    // The same changed exit after an instruction; the dictation ended
    // without one, through the text recording's exit, which is the lists'.
    let stored = stored();
    let listed = ended(&stored, None, false);
    let prompt = other_prompt(&stored, listed.taken.prompt_id.as_deref());
    let followed = changed_after_instruction(&stored, |exit| {
        instruction_step(exit).prompt_id = Some(prompt.clone());
        instruction_step(exit)
            .values
            .insert("post_process_timeout_secs".to_string(), json!(1));
    });
    let snapshot = ended(&stored, Some(&followed), false);
    assert_eq!(snapshot.taken, listed.taken);
    assert_eq!(snapshot.values, listed.values);
}

#[test]
fn a_workflow_the_lists_make_runs_with_the_same_values_with_or_without_an_instruction() {
    for mode in [
        PostProcessMode::WithInstructionKey,
        PostProcessMode::Always,
        PostProcessMode::Never,
    ] {
        let mut stored = stored();
        stored.post_process_mode = mode;
        let text = ended(&stored, None, false).with_spoken_instruction(false);
        let spoken = ended(&stored, None, true).with_spoken_instruction(false);
        assert_eq!(spoken.taken, text.taken, "{mode:?}");
        assert_eq!(spoken.values, text.values, "{mode:?}");
        assert_eq!(spoken.with_context, text.with_context, "{mode:?}");
        assert_eq!(spoken.post_process, text.post_process, "{mode:?}");
        assert_eq!(spoken.carried, text.carried, "{mode:?}");
    }
}
