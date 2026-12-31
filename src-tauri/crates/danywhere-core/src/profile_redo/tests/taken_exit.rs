//! A redo does with the text what its dictation did with it, also where
//! several transitions of the workflow end a recording alike: where the text
//! and a spoken instruction lead into the same states, the end alone doesn't
//! say which one the dictation took.

use super::*;
use crate::end_keys::EndChoice;
use crate::workflow::edit::Edit;
use crate::workflow::stored::taken::testing::{
    both_record_both, edited, exit, followed, states, two_states, END,
};
use crate::workflow::{Action, Exit, On, Step};
use testing::{FakeRedo, RedoCall};

/// An application without a profile of its own: its text goes by the defaults.
const EDITOR: &str = "com.apple.TextEdit";

fn end() -> EndChoice {
    EndChoice::Key(END.to_string())
}

/// What a dictation with a spoken instruction in the defaults of `settings`
/// remembers as entry `entry_id` where F9 ended it through `taken`.
fn made_through(settings: &AppSettings, taken: &Exit, entry_id: i64) -> MadeWith {
    let inputs = crate::dictation_snapshot::SnapshotInputs {
        stored: settings,
        own_profile: None,
        end: &end(),
        binding_id: "start_key:start",
        transcribed_with_end_values: false,
        streaming: false,
        session: 1,
        cancel_generation: 0,
        collected: &crate::context_collection::NoCollection,
        recording_began_ms: 0,
    };
    let snapshot = crate::dictation_snapshot::build_followed_spoken(
        inputs,
        Some(&followed(settings)),
        true,
        Some(&taken.id),
    )
    .with_spoken_instruction(false);
    let asks = |step: &Step| step.action == Action::PostProcessWithInstruction;
    // The dictation itself does what the transition says.
    assert_eq!(snapshot.post_process, taken.steps.iter().any(asks));
    snapshot.made_with(entry_id)
}

/// The entry of a dictation with a spoken instruction, `polished` by a
/// language model or as it was dictated.
fn instructed(polished: bool) -> HistoryEntry {
    let mut versions = vec![transcription("hallo")];
    if polished {
        versions.push(test_version("Hallo.", VersionAuthor::Ai));
    }
    HistoryEntry {
        spoken_instruction: Some("höflicher".to_string()),
        ..entry(versions)
    }
}

/// The instructions each post-processing of `ports` went with.
fn instructions(ports: &FakeRedo) -> Vec<Option<String>> {
    let calls = ports.take().into_iter();
    calls
        .filter_map(|call| match call {
            RedoCall::PostProcess { instruction, .. } => Some(instruction),
            _ => None,
        })
        .collect()
}

/// The dictation went through the first state's F9 to a language model with
/// its instruction; the second's would only insert it.
#[test]
fn in_its_own_profile_a_redo_keeps_what_the_dictation_made_with_the_instruction() {
    let settings = two_states(choosing_mail(|_| {}), true);
    let (first, _) = states(&settings);
    let e = instructed(true);
    let made = made_through(&settings, &exit(&settings, first, On::Press, "f9"), e.id);
    let ports = FakeRedo::new(settings.clone(), Some(EDITOR), Some(made));
    let insert = for_insert(&ports, &e, &settings, &|_| {}).expect("choosing");
    assert!(!insert.other_profile);
    // What it made goes in: nothing is taken back to what was dictated, and
    // nothing is asked again.
    assert_eq!(insert.text, None);
    assert_eq!(instructions(&ports), Vec::<Option<String>>::new());
}

/// The dictation went in as it was spoken through the first state's F9; the
/// second's would send it to a language model.
#[test]
fn in_its_own_profile_a_redo_asks_nobody_whom_the_dictation_did_not_ask() {
    let settings = two_states(choosing_mail(|_| {}), false);
    let (first, _) = states(&settings);
    let e = instructed(false);
    let made = made_through(&settings, &exit(&settings, first, On::Press, "f9"), e.id);
    let ports = FakeRedo::new(settings.clone(), Some(EDITOR), Some(made));
    let insert = for_insert(&ports, &e, &settings, &|_| {}).expect("choosing");
    assert_eq!(insert.text, None);
    assert_eq!(instructions(&ports), Vec::<Option<String>>::new());
}

/// Each state records the text or the instruction, so that none is left for
/// the instruction alone: F9 of each ends only one of them, which the end says.
#[test]
fn a_redo_keeps_the_instruction_where_every_state_records_both() {
    let settings = both_record_both(choosing_mail(|_| {}));
    let second = exit(&settings, crate::workflow::REST, On::Press, "f6").to;
    let e = instructed(true);
    let made = made_through(&settings, &exit(&settings, second, On::Press, "f9"), e.id);
    let ports = FakeRedo::new(settings.clone(), Some(EDITOR), Some(made));
    let insert = for_insert(&ports, &e, &settings, &|_| {}).expect("choosing");
    assert_eq!(insert.text, None);
    assert_eq!(instructions(&ports), Vec::<Option<String>>::new());
}

#[test]
fn a_redo_for_a_profile_with_the_same_workflow_goes_with_the_instruction() {
    // Mail has prompts of its own and follows the defaults' workflow.
    let mut settings = two_states(choosing_mail(|_| {}), true);
    let mut mail = crate::profiles::profile_for_test(&settings, "mail", "Mail", formal);
    mail.apps = strings(&["com.apple.mail"]);
    assert!(!mail.own.contains("workflow"), "mail follows the defaults");
    settings.profiles.retain(|profile| profile.id != "mail");
    settings.profiles.push(mail);
    let (first, _) = states(&settings);
    let e = instructed(true);
    let made = made_through(&settings, &exit(&settings, first, On::Press, "f9"), e.id);
    let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
    let insert = for_insert(&ports, &e, &settings, &|_| {}).expect("choosing");
    assert!(insert.other_profile);
    assert_eq!(insert.text.as_deref(), Some("POLISHED"));
    assert_eq!(instructions(&ports), [Some("höflicher".to_string())]);
}

/// The text as it was dictated: where the end alone says it, the second state's
/// F9 is read, which only inserts.
const DICTATED: Option<&str> = Some("hallo");

#[test]
fn a_dictation_that_does_not_say_which_one_it_took_goes_by_its_end() {
    let settings = two_states(choosing_mail(|_| {}), true);
    let (first, _) = states(&settings);
    let e = instructed(true);
    let made = MadeWith {
        ended_through: None,
        ..made_through(&settings, &exit(&settings, first, On::Press, "f9"), e.id)
    };
    let ports = FakeRedo::new(settings.clone(), Some(EDITOR), Some(made));
    let insert = for_insert(&ports, &e, &settings, &|_| {}).expect("choosing");
    assert_eq!(insert.text.as_deref(), DICTATED);
}

#[test]
fn a_transition_changed_since_counts_no_more() {
    let before = two_states(choosing_mail(|_| {}), true);
    let (first, _) = states(&before);
    let mut taken = exit(&before, first, On::Press, "f9");
    let e = instructed(true);
    let made = made_through(&before, &taken, e.id);
    taken.steps.push(Step::with_key(Action::SendKey, "Enter"));
    let change = Edit::SetStepsOfEnd {
        exit: taken.id.clone(),
        steps: taken.steps.clone(),
    };
    let settings = edited(&before, vec![change]);
    assert_eq!(exit(&settings, first, On::Press, "f9").steps, taken.steps);
    let ports = FakeRedo::new(settings.clone(), Some(EDITOR), Some(made));
    let insert = for_insert(&ports, &e, &settings, &|_| {}).expect("choosing");
    assert_eq!(insert.text.as_deref(), DICTATED);
}
