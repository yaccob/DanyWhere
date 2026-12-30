//! Whether a dictation's end checks the names of the word lists: the
//! steps of an exit a person changed say it (`Action::CheckNames`), the
//! layer's switch says it for the lists' workflow
//! (`word_list_check::names_checked`), and the snapshot carries the answer
//! in the settings every later step reads (`word_list_check::whom`).

use std::sync::Arc;

use super::*;
use crate::append_text::KeyPlatform;
use crate::profiles::ensure_profiles;
use crate::settings::PostProcessMode;
use crate::workflow::{Action, Followed, Origin, Step};

const START: &str = "start_key:start";
const PLAIN: &str = "plain";

fn stored(switch: bool) -> AppSettings {
    let mut settings = crate::end_keys::with_two_ends(crate::settings::get_default_settings());
    settings.post_process_mode = PostProcessMode::WithInstructionKey;
    settings.word_list_llm_check = switch;
    ensure_profiles(&mut settings);
    settings
}

/// The lists' workflow of `stored` with every exit that stands for the
/// plain end out of the text recording's circle, without post-processing,
/// checking the names where `checks` and not where it doesn't.
fn changed(stored: &AppSettings, checks: bool) -> Followed {
    let values = ProfileValues::from_settings(stored);
    let hold_ms = stored.hold_threshold_ms;
    let platform = KeyPlatform::current();
    let library = stored.keyboard_implementation;
    let mut kept = crate::workflow::make(&values, hold_ms, platform, library);
    let mut workflow = crate::workflow::edit::with_origins(&kept.made.workflow, &kept.made);
    let mut count = 0;
    for exit in &mut workflow.exits {
        let stands_for = kept.made.origins.get(&exit.id)
            == Some(&Origin::Ends(EndChoice::Key(PLAIN.to_string())));
        let post_processes = exit.steps.iter().any(|step| {
            matches!(
                step.action,
                Action::PostProcess | Action::PostProcessWithInstruction
            )
        });
        if !stands_for || post_processes {
            continue;
        }
        exit.steps.retain(|step| step.action != Action::CheckNames);
        if checks {
            let at = exit
                .steps
                .iter()
                .position(|step| step.action == Action::Recognize)
                .unwrap();
            exit.steps.insert(at + 1, Step::of(Action::CheckNames));
        }
        count += 1;
    }
    assert!(count > 0);
    let sha = crate::workflow::stored::changed_checksum(&values, hold_ms, platform, library);
    kept.values.workflow = Some(crate::workflow::stored::stored_form(&workflow, &sha, false));
    kept.made.workflow = workflow;
    kept.runs = true;
    Followed {
        layer: stored.active_profile_id.clone(),
        kept: Arc::new(kept),
        ended: None,
    }
}

fn ended(stored: &AppSettings, followed: Option<&Followed>) -> DictationSnapshot {
    let end = EndChoice::Key(PLAIN.to_string());
    build_followed(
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
    )
}

#[test]
fn the_lists_workflow_checks_as_the_switch_says() {
    for switch in [false, true] {
        let snapshot = ended(&stored(switch), None);
        assert!(!snapshot.post_process);
        assert_eq!(snapshot.settings.word_list_llm_check, switch);
        assert_eq!(snapshot.values.word_list_llm_check, switch);
    }
}

#[test]
fn a_changed_exit_checks_as_its_steps_say_whatever_the_switch() {
    for switch in [false, true] {
        let stored = stored(switch);
        for checks in [false, true] {
            let followed = changed(&stored, checks);
            let snapshot = ended(&stored, Some(&followed));
            // An exit as the lists make it is no changed one.
            assert_eq!(snapshot.carried.is_some(), checks != switch);
            assert!(!snapshot.post_process);
            assert_eq!(
                snapshot.settings.word_list_llm_check, checks,
                "switch {switch}, step {checks}"
            );
            assert_eq!(snapshot.values.word_list_llm_check, checks);
        }
    }
}

#[test]
fn the_end_that_only_inserts_checks_as_the_first_end_shortcut() {
    // The overlay's button while another app holds the keys.
    for (switch, ends, checks) in [
        (true, vec![PLAIN], true),
        (true, vec!["post_process"], false),
        (true, vec![PLAIN, "post_process"], true),
        (false, vec![PLAIN], true),
    ] {
        let mut stored = stored(switch);
        crate::workflow::stored::check_names::testing::checking_at(
            &mut stored,
            crate::profiles::DEFAULT_PROFILE_ID,
            &ends,
        );
        let snapshot = build_followed(
            SnapshotInputs {
                stored: &stored,
                own_profile: None,
                end: &EndChoice::InsertOnly,
                binding_id: START,
                transcribed_with_end_values: false,
                streaming: false,
                session: 1,
                cancel_generation: 0,
                collected: &crate::context_collection::NoCollection,
                recording_began_ms: 0,
            },
            None,
        );
        assert_eq!(
            snapshot.settings.word_list_llm_check, checks,
            "{switch} {ends:?}"
        );
    }
}

#[test]
fn the_rule_reads_the_step_where_the_workflow_says_it_and_else_the_switch() {
    use crate::word_list_check::names_checked;
    assert!(names_checked(Some(true), false));
    assert!(!names_checked(Some(false), true));
    assert!(names_checked(None, true));
    assert!(!names_checked(None, false));
}
