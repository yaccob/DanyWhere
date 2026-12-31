//! The command from outside `--toggle-transcription` where it ends a
//! recording as no key of the workflow does (`workflow::stored::no_exit`):
//! the page names the command but not what it does with the text, and no
//! change there reaches it. In a workflow a person changed, whether its text
//! goes to a language model and what goes along is then what the exit of the
//! end shortcut it ends as says, else the first end shortcut's.

use super::no_exit_tests::{as_held, builtin, edited, factory, first_end};
use super::*;
use crate::append_text::KeyPlatform;
use crate::end_keys::EndKey;
use crate::settings::PostProcessMode;
use crate::workflow::edit::Edit;
use crate::workflow::stored::check_names::{at_end, End, MadeBy};
use crate::workflow::{
    Action, Exit, Followed, KeptWorkflows, On, Origin, PiecesOverride, RuleOverride, Step,
};

const START: &str = "start_key:start";

/// The end `--toggle-transcription` takes with `settings`, with
/// post-processing named where `with`.
fn command(settings: &AppSettings, with: bool) -> EndChoice {
    let values = ProfileValues::from_settings(settings);
    crate::start_keys::remote_toggle(&values, with)
        .expect("a command ends a recording")
        .1
}

/// What `end` does; told the exit a command took to it, it does the same.
fn ended(settings: &AppSettings, end: &EndChoice, spoken: bool) -> DictationSnapshot {
    let build = |followed: Option<&Followed>, exit: Option<&str>| {
        let inputs = SnapshotInputs {
            stored: settings,
            own_profile: None,
            end,
            binding_id: START,
            transcribed_with_end_values: false,
            streaming: false,
            session: 1,
            cancel_generation: 0,
            collected: &OnePiece,
            recording_began_ms: 0,
        };
        let snapshot = build_followed_spoken(inputs, followed, spoken, exit);
        if spoken {
            snapshot.with_spoken_instruction(false)
        } else {
            snapshot
        }
    };
    let alone = build(None, None);
    let (platform, library) = (KeyPlatform::current(), settings.keyboard_implementation);
    let followed = Followed {
        layer: settings.active_profile_id.clone(),
        kept: KeptWorkflows::default().of(settings, platform, library),
    };
    let made = &followed.kept.made;
    let commands = made.workflow.exits.iter().filter(|exit| {
        exit.on == On::Command && made.origins.get(&exit.id) == Some(&Origin::Ends(end.clone()))
    });
    for exit in commands {
        let told = build(Some(&followed), Some(&exit.id));
        assert_eq!(told.carried, alone.carried, "{exit:?}");
        assert_eq!(told.post_process, alone.post_process, "{exit:?}");
    }
    alone
}

struct OnePiece;

impl CollectedPieces for OnePiece {
    fn context_pieces(&self) -> Result<Vec<ContextPiece>, String> {
        Ok(vec![ContextPiece {
            text: "Kranichzug".to_string(),
            app: None,
        }])
    }
    fn tally(&self) -> Result<Tally, String> {
        Ok(Tally::default())
    }
}

fn is_post_processing(step: &Step) -> bool {
    crate::workflow::step_values::post_processes(&step.action)
}

/// `settings` with `change` made at every exit a key takes that ends a
/// recording, as the page changes a box; no command's exit by itself.
fn at_the_keys(
    settings: &AppSettings,
    change: impl Fn(&Exit, &EndChoice) -> Option<Edit>,
) -> AppSettings {
    edited(settings, |exit, end| {
        end.filter(|_| exit.on != On::Command)
            .and_then(|end| change(exit, end))
    })
}

fn with_steps(exit: &Exit, change: impl Fn(&mut Vec<Step>)) -> Option<Edit> {
    let mut steps = exit.steps.clone();
    change(&mut steps);
    (steps != exit.steps).then(|| Edit::SetStepsOfEnd {
        exit: exit.id.clone(),
        steps,
    })
}

fn without_post_processing(exit: &Exit, _: &EndChoice) -> Option<Edit> {
    with_steps(exit, |steps| steps.retain(|step| !is_post_processing(step)))
}

fn delivered(snapshot: &DictationSnapshot) -> Vec<Action> {
    snapshot
        .carried
        .iter()
        .flatten()
        .map(|step| step.action.clone())
        .filter(|action| {
            matches!(
                action,
                Action::Insert | Action::Clipboard | Action::TypeText | Action::SendKey
            )
        })
        .collect()
}

#[test]
fn no_text_goes_to_a_model_where_no_key_of_the_workflow_post_processes() {
    for stored in [
        factory(PostProcessMode::Always),
        builtin(PostProcessMode::Always),
    ] {
        let end = command(&stored, false);
        for spoken in [false, true] {
            assert!(ended(&stored, &end, spoken).post_process, "before");
            let changed = at_the_keys(&stored, without_post_processing);
            assert!(
                !ended(&changed, &end, spoken).post_process,
                "{end:?} spoken {spoken}: the text goes to a model"
            );
        }
    }
}

#[test]
fn the_context_and_earlier_dictations_stay_behind_where_every_key_leaves_them() {
    let mut settings = crate::end_keys::with_builtin_ends(crate::settings::get_default_settings());
    settings.post_process_mode = PostProcessMode::Always;
    for end in &mut settings.end_keys {
        end.send_context = true;
    }
    let stored = as_held(settings);
    let end = command(&stored, false);
    let before = ended(&stored, &end, false);
    assert!(before.post_process && before.pieces_go() && before.with_context);
    let changed = at_the_keys(&stored, |exit, _| {
        let steps = with_steps(exit, |steps| {
            for step in steps.iter_mut().filter(|step| is_post_processing(step)) {
                step.earlier_dictations = Some(false);
            }
        });
        let pieces = Edit::SetPiecesOfEnd {
            exit: exit.id.clone(),
            pieces: Some(PiecesOverride {
                context: Some(RuleOverride {
                    along: Some(false),
                    ..RuleOverride::default()
                }),
                ..PiecesOverride::default()
            }),
        };
        Some(Edit::Several {
            edits: steps.into_iter().chain([pieces]).collect(),
        })
    });
    let after = ended(&changed, &end, false);
    assert!(after.post_process);
    assert!(!after.pieces_go(), "the context goes along");
    assert!(!after.with_context, "earlier dictations go along");
}

/// Where the text goes is the command's own, a key it presses too.
#[test]
fn the_text_goes_where_it_went() {
    let mut settings = crate::end_keys::with_builtin_ends(crate::settings::get_default_settings());
    settings.post_process_mode = PostProcessMode::Always;
    settings.end_keys[0].append_text = "!{Enter}".to_string();
    let stored = as_held(settings);
    let end = command(&stored, false);
    let changed = at_the_keys(&stored, |exit, _| {
        with_steps(exit, |steps| {
            steps.retain(|step| {
                !is_post_processing(step)
                    && !matches!(step.action, Action::TypeText | Action::SendKey)
            })
        })
    });
    let snapshot = ended(&changed, &end, false);
    assert!(!snapshot.post_process);
    assert_eq!(
        delivered(&snapshot),
        [Action::Insert, Action::TypeText, Action::SendKey]
    );
    assert_eq!(snapshot.end, stored.end_keys[0]);
}

/// A key's exit gone, the first end shortcut that still has one counts.
#[test]
fn without_the_exit_of_its_end_it_follows_the_next_end_shortcut() {
    let mut settings = crate::settings::get_default_settings();
    settings.end_keys.push(EndKey {
        id: "end_1795307930035".to_string(),
        shortcut: "ctrl+e".to_string(),
        ..EndKey::default()
    });
    settings.post_process_mode = PostProcessMode::Always;
    let stored = as_held(settings);
    let end = command(&stored, false);
    assert!(matches!(end, EndChoice::Held(_)), "{end:?}");
    let first = first_end(&stored);
    // The hold shortcut the command ends as is gone, and so is the first
    // end's exit.
    let changed = edited(&stored, |exit, end| match end {
        Some(EndChoice::Held(_)) if exit.on != On::Command => Some(Edit::RemoveExit {
            exit: exit.id.clone(),
        }),
        Some(end) if *end == first => Some(Edit::RemoveExit {
            exit: exit.id.clone(),
        }),
        Some(end @ EndChoice::Key(_)) => without_post_processing(exit, end),
        _ => None,
    });
    assert!(!ended(&changed, &end, false).post_process);
}

/// A check of the names asks a model as well.
#[test]
fn no_names_go_to_a_model_where_no_key_of_the_workflow_checks_them() {
    let stored = as_held(AppSettings {
        word_list_llm_check: true,
        ..builtin(PostProcessMode::Never)
    });
    let end = command(&stored, false);
    let changed = at_the_keys(&stored, |exit, _| {
        with_steps(exit, |steps| {
            steps.retain(|step| step.action != Action::CheckNames)
        })
    });
    let values = ProfileValues::from_settings(&changed);
    let by = MadeBy::of(&changed);
    assert_eq!(
        at_end(&values, End::Choice(&end), false, None, &by),
        Some(false)
    );
    assert!(!ended(&changed, &end, false).values.word_list_llm_check);
}

// ---- What stays ------------------------------------------------------------

#[test]
fn the_command_that_names_post_processing_keeps_its_meaning() {
    for stored in [
        factory(PostProcessMode::Always),
        builtin(PostProcessMode::Always),
    ] {
        let changed = at_the_keys(&stored, without_post_processing);
        assert!(ended(&changed, &command(&stored, true), false).post_process);
    }
}

/// A key that post-processes now makes no command do so that didn't.
#[test]
fn it_post_processes_nothing_it_did_not() {
    let stored = builtin(PostProcessMode::WithInstructionKey);
    let end = command(&stored, false);
    assert!(!ended(&stored, &end, false).post_process);
    let changed = at_the_keys(&stored, |exit, _| {
        with_steps(exit, |steps| {
            if !steps.iter().any(is_post_processing) {
                let at = steps
                    .iter()
                    .position(|step| step.action == Action::Recognize)
                    .expect("an end recognizes");
                steps.insert(at + 1, Step::of(Action::PostProcess));
            }
        })
    });
    assert!(!ended(&changed, &end, false).post_process);
}

/// Changed elsewhere, or not at all, it does as before.
#[test]
fn a_change_elsewhere_changes_nothing_for_it() {
    for mode in [
        PostProcessMode::Never,
        PostProcessMode::WithInstructionKey,
        PostProcessMode::Always,
    ] {
        for stored in [factory(mode), builtin(mode)] {
            let mut changed = stored.clone();
            crate::workflow::stored::edit_layer(
                &mut changed,
                crate::profiles::DEFAULT_PROFILE_ID,
                &Edit::SetHoldMs { ms: 730 },
                KeyPlatform::current(),
            )
            .expect("the page takes the change");
            crate::workflow::stored::settle(&mut changed, KeyPlatform::current(), None);
            for with in [false, true] {
                let end = command(&stored, with);
                for spoken in [false, true] {
                    let before = ended(&stored, &end, spoken);
                    let now = ended(&changed, &end, spoken);
                    assert_eq!(now.post_process, before.post_process, "{mode:?} {end:?}");
                    assert_eq!(now.pieces_go(), before.pieces_go(), "{mode:?} {end:?}");
                    assert_eq!(now.with_context, before.with_context, "{mode:?} {end:?}");
                    assert_eq!(now.end, before.end, "{mode:?} {end:?}");
                    assert_eq!(now.carried, before.carried, "{mode:?} {end:?}");
                }
            }
        }
    }
}
