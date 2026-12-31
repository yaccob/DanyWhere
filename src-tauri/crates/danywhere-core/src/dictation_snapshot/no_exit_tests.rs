//! Ends no exit of the workflow stands for (`workflow::stored::no_exit`): the
//! overlay's button "Insert" while another app holds the keys, and a start
//! shortcut's press as the way out then (`EndChoice::InsertOnly`), and
//! "Copy Last Transcript" during a recording and the service "End
//! Dictation", which end it as a press of its own key would
//! (`EndChoice::ByNoKey`). In a workflow a person changed
//! on the page, a dictation they end does what the end they take does
//! there, but presses no key after the text; with the workflow the lists
//! make it does as it always did.

use serde_json::json;

use super::*;
use crate::append_text::KeyPlatform;
use crate::end_keys::{EndKey, INSERT_ONLY_ID};
use crate::profiles::{ensure_profiles, DEFAULT_PROFILE_ID};
use crate::settings::PostProcessMode;
use crate::start_keys::StartKey;
use crate::workflow::edit::Edit;
use crate::workflow::{
    Action, Exit, On, Origin, PiecesOverride, RuleOverride, Step, Workflow, REST,
};

const START: &str = "start_key:start";

const MODES: [PostProcessMode; 3] = [
    PostProcessMode::Never,
    PostProcessMode::WithInstructionKey,
    PostProcessMode::Always,
];

/// `settings` as the app holds them, each layer with its workflow.
pub(super) fn as_held(mut settings: AppSettings) -> AppSettings {
    settings.default_values = Some(ProfileValues::from_settings(&settings));
    ensure_profiles(&mut settings);
    crate::workflow::stored::settle(&mut settings, KeyPlatform::current(), None);
    settings
}

/// A new installation in `mode` once its first setup is finished: its key
/// held inserts as spoken, tapped it post-processes.
pub(super) fn factory(mode: PostProcessMode) -> AppSettings {
    as_held(AppSettings {
        post_process_mode: mode,
        onboarding_completed: true,
        ..crate::settings::get_default_settings()
    })
}

/// The two built-in ends in `mode`, neither with the box "Post-process".
pub(super) fn builtin(mode: PostProcessMode) -> AppSettings {
    as_held(AppSettings {
        post_process_mode: mode,
        ..crate::end_keys::with_builtin_ends(crate::settings::get_default_settings())
    })
}

/// The end of the first end shortcut of `settings`.
pub(super) fn first_end(settings: &AppSettings) -> EndChoice {
    EndChoice::Key(settings.end_keys[0].id.clone())
}

/// `settings` with the edits `change` gives for the exits of the defaults'
/// workflow, each with the end it stands for, made as the page makes them.
pub(super) fn edited(
    settings: &AppSettings,
    change: impl Fn(&Exit, Option<&EndChoice>) -> Option<Edit>,
) -> AppSettings {
    let mut settings = settings.clone();
    let made = crate::workflow::from_lists(
        &ProfileValues::from_settings(&settings),
        settings.hold_threshold_ms,
        KeyPlatform::current(),
        settings.keyboard_implementation,
    );
    let held = settings.default_values.as_ref().unwrap();
    let workflow = Workflow::from_json(held.workflow.as_ref().unwrap()).unwrap();
    let edits: Vec<Edit> = workflow
        .exits
        .iter()
        .filter_map(|exit| {
            let end = match made.origins.get(&exit.id) {
                Some(Origin::Ends(end)) => Some(end),
                _ => None,
            };
            change(exit, end)
        })
        .collect();
    assert!(!edits.is_empty(), "the change finds no exit");
    crate::workflow::stored::edit_layer(
        &mut settings,
        DEFAULT_PROFILE_ID,
        &Edit::Several { edits },
        KeyPlatform::current(),
    )
    .expect("the page takes the change");
    crate::workflow::stored::settle(&mut settings, KeyPlatform::current(), None);
    settings
}

/// The steps of `exit` as `change` leaves them, where that changes them.
fn steps(exit: &Exit, change: impl Fn(&mut Vec<Step>)) -> Option<Edit> {
    let mut steps = exit.steps.clone();
    change(&mut steps);
    (steps != exit.steps).then(|| Edit::SetSteps {
        exit: exit.id.clone(),
        steps,
    })
}

fn post_processes(step: &Step) -> bool {
    matches!(
        step.action,
        Action::PostProcess | Action::PostProcessWithInstruction
    )
}

/// The exit's rule that the context stays behind.
fn no_context(exit: &Exit) -> Edit {
    Edit::SetPieces {
        exit: exit.id.clone(),
        pieces: Some(PiecesOverride {
            context: Some(RuleOverride {
                along: Some(false),
                ..RuleOverride::default()
            }),
            ..PiecesOverride::default()
        }),
    }
}

/// `settings` with a hold time of its own in the workflow: a change that
/// has nothing to do with any end.
fn changed_elsewhere(settings: &AppSettings) -> AppSettings {
    let mut settings = settings.clone();
    crate::workflow::stored::edit_layer(
        &mut settings,
        DEFAULT_PROFILE_ID,
        &Edit::SetHoldMs { ms: 730 },
        KeyPlatform::current(),
    )
    .expect("the page takes the change");
    crate::workflow::stored::settle(&mut settings, KeyPlatform::current(), None);
    settings
}

fn ended(stored: &AppSettings, end: EndChoice, spoken: bool) -> DictationSnapshot {
    let snapshot = build_followed_spoken(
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
        None,
        spoken,
        None,
    );
    if spoken {
        snapshot.with_spoken_instruction(false)
    } else {
        snapshot
    }
}

fn by_the_button(stored: &AppSettings) -> DictationSnapshot {
    ended(stored, EndChoice::InsertOnly, false)
}

/// What delivers its text, in order: the steps it carries out, else its
/// entry's.
fn delivered(snapshot: &DictationSnapshot) -> Vec<Action> {
    let steps = snapshot
        .carried
        .clone()
        .unwrap_or_else(|| crate::end_steps::delivery_steps(&snapshot.end, KeyPlatform::current()));
    steps
        .into_iter()
        .map(|step| step.action)
        .filter(|action| {
            matches!(
                action,
                Action::Insert | Action::Clipboard | Action::TypeText | Action::SendKey
            )
        })
        .collect()
}

// ---- The lists' workflow: as before -----------------------------------------

#[test]
fn with_the_lists_workflow_it_post_processes_by_the_mode_alone_in_every_mode() {
    for mode in MODES {
        for stored in [factory(mode), builtin(mode)] {
            let snapshot = by_the_button(&stored);
            assert_eq!(snapshot.post_process, mode == PostProcessMode::Always);
            assert_eq!(snapshot.end.id, INSERT_ONLY_ID);
            assert_eq!(snapshot.end.append_text, "");
            assert_eq!(snapshot.carried, None, "{mode:?}");
            assert_eq!(snapshot.taken.prompt_id, None);
            assert!(!snapshot.with_context, "{mode:?}");
            assert_eq!(snapshot.pieces_go(), mode == PostProcessMode::Always);
            // After a spoken instruction: unless the profile never does.
            let after = ended(&stored, EndChoice::InsertOnly, true);
            assert_eq!(after.post_process, mode != PostProcessMode::Never);
            assert_eq!(after.carried, None, "{mode:?}");
        }
    }
}

#[test]
fn context_the_first_end_shortcut_leaves_behind_stays_behind_without_a_changed_workflow() {
    for (first, others) in [(false, false), (false, true), (true, false)] {
        let mut settings =
            crate::end_keys::with_builtin_ends(crate::settings::get_default_settings());
        settings.post_process_mode = PostProcessMode::Always;
        for (nr, end) in settings.end_keys.iter_mut().enumerate() {
            end.send_collected_context = if nr == 0 { first } else { others };
        }
        let stored = as_held(settings);
        let snapshot = by_the_button(&stored);
        assert!(snapshot.post_process);
        assert_eq!(snapshot.carried, None);
        assert_eq!(snapshot.pieces_go(), first, "{first} {others}");
        let after = ended(&stored, EndChoice::InsertOnly, true);
        assert_eq!(after.pieces_go(), first, "{first} {others}");
    }
}

// ---- "Insert" where no key ends the recording: never a language model --------

/// In every mode, in the lists' workflow and a changed one, whatever the ends
/// there ask, and after a spoken instruction: the text goes in as spoken.
#[test]
fn as_spoken_asks_no_language_model_whatever_the_profile_and_its_workflow_say() {
    for mode in MODES {
        for mut stored in [factory(mode), builtin(mode)] {
            stored.word_list_llm_check = true;
            let stored = as_held(stored);
            for stored in [changed_elsewhere(&stored), stored] {
                for spoken in [false, true] {
                    let name = format!("{mode:?}, spoken: {spoken}");
                    let snapshot = ended(&stored, EndChoice::AsSpoken, spoken);
                    assert!(!snapshot.post_process, "{name}");
                    assert!(!snapshot.with_context, "{name}");
                    assert!(!snapshot.pieces_go(), "{name}");
                    assert!(!snapshot.settings.word_list_llm_check, "{name}");
                    assert!(!snapshot.values.word_list_llm_check, "{name}");
                    assert_eq!(delivered(&snapshot), [Action::Insert], "{name}");
                    assert_eq!(snapshot.end.id, crate::end_keys::AS_SPOKEN_ID);
                    assert_eq!(snapshot.end.append_text, "");
                    let values = ProfileValues::from_settings(&stored);
                    let id = crate::end_keys::AS_SPOKEN_ID;
                    assert_eq!(
                        crate::end_keys::choice_of_id(&values, id),
                        EndChoice::AsSpoken
                    );
                    assert_eq!(
                        crate::end_keys::find_end(&values, id),
                        Some(snapshot.end.clone())
                    );
                }
            }
        }
    }
}

// ---- A changed workflow: as the end it takes there --------------------------

#[test]
fn it_post_processes_as_the_first_end_shortcut_s_exit_says_in_every_mode() {
    // Wherever the workflow was changed: a new installation's first end
    // shortcut post-processes on request, the built-in ones don't.
    for mode in MODES {
        let asks = mode != PostProcessMode::Never;
        let snapshot = by_the_button(&changed_elsewhere(&factory(mode)));
        assert_eq!(snapshot.post_process, asks, "{mode:?}");
        assert_eq!(snapshot.end.id, INSERT_ONLY_ID);
        assert_eq!(delivered(&snapshot), [Action::Insert]);
        let snapshot = by_the_button(&changed_elsewhere(&builtin(mode)));
        assert_eq!(
            snapshot.post_process,
            mode == PostProcessMode::Always,
            "{mode:?}"
        );
    }
}

#[test]
fn without_post_processing_set_up_it_says_so_once_as_the_first_end_shortcut() {
    for told in [false, true] {
        let stored = changed_elsewhere(&AppSettings {
            not_set_up_told: told,
            ..factory(PostProcessMode::WithInstructionKey)
        });
        let first = ended(&stored, first_end(&stored), false);
        assert_eq!(first.post_process, !told);
        assert_eq!(by_the_button(&stored).post_process, !told, "told: {told}");
    }
}

#[test]
fn another_end_s_post_processing_is_not_its_own() {
    // Only the first end shortcut lost its step; every other end keeps it.
    let stored = builtin(PostProcessMode::Always);
    let first = first_end(&stored);
    let changed = edited(&stored, |exit, end| {
        (end == Some(&first))
            .then(|| steps(exit, |steps| steps.retain(|step| !post_processes(step))))
            .flatten()
    });
    assert!(!by_the_button(&changed).post_process);
    // And the other way round.
    let changed = edited(&stored, |exit, end| {
        (end.is_some() && end != Some(&first) && exit.from != REST)
            .then(|| steps(exit, |steps| steps.retain(|step| !post_processes(step))))
            .flatten()
    });
    assert!(by_the_button(&changed).post_process);
}

#[test]
fn without_post_processing_at_any_end_it_sends_nothing() {
    let changed = edited(&factory(PostProcessMode::Always), |exit, _| {
        steps(exit, |steps| steps.retain(|step| !post_processes(step)))
    });
    let snapshot = by_the_button(&changed);
    assert!(!snapshot.post_process);
    assert!(!snapshot.pieces_go());
    assert_eq!(delivered(&snapshot), [Action::Insert]);
    // Nor after a spoken instruction, whose ends lost it too.
    let after = ended(&changed, EndChoice::InsertOnly, true);
    assert!(!after.post_process);
}

#[test]
fn it_takes_what_goes_along_and_the_values_of_the_end_it_takes() {
    let stored = factory(PostProcessMode::Always);
    let secs = stored.post_process_timeout_secs + 7;
    let changed = edited(&stored, |exit, end| {
        end?;
        steps(exit, |steps| {
            for step in steps.iter_mut().filter(|step| post_processes(step)) {
                step.prompt_id = Some("prompt_1797000000001".to_string());
                step.earlier_dictations = Some(true);
                step.values
                    .insert("post_process_timeout_secs".to_string(), json!(secs));
            }
        })
    });
    let snapshot = by_the_button(&changed);
    assert!(snapshot.post_process);
    assert!(snapshot.with_context);
    assert_eq!(
        snapshot.taken.prompt_id.as_deref(),
        Some("prompt_1797000000001")
    );
    assert_eq!(snapshot.settings.post_process_timeout_secs, secs);
}

#[test]
fn context_every_end_leaves_behind_stays_behind_with_it_too() {
    let changed = edited(&factory(PostProcessMode::Always), |exit, end| {
        end.map(|_| no_context(exit))
    });
    let snapshot = by_the_button(&changed);
    assert!(snapshot.post_process);
    assert!(!snapshot.pieces_go());
    let after = ended(&changed, EndChoice::InsertOnly, true);
    assert!(after.post_process);
    assert!(!after.pieces_go());
}

#[test]
fn context_the_first_end_shortcut_leaves_behind_stays_behind_with_it_too() {
    for stored in [
        factory(PostProcessMode::Always),
        builtin(PostProcessMode::Always),
    ] {
        let first = first_end(&stored);
        let changed = edited(&stored, |exit, end| {
            (end == Some(&first)).then(|| no_context(exit))
        });
        let snapshot = by_the_button(&changed);
        assert!(snapshot.post_process);
        assert!(!snapshot.pieces_go());
    }
}

#[test]
fn it_presses_no_key_and_types_nothing_whatever_its_end_does() {
    // A Return could send a message unasked (`EndChoice::InsertOnly`).
    let changed = edited(&factory(PostProcessMode::Always), |exit, end| {
        end?;
        steps(exit, |steps| {
            steps.push(Step::type_text(" (sent)"));
            steps.push(Step::with_key(Action::SendKey, "Enter"));
        })
    });
    assert_eq!(delivered(&by_the_button(&changed)), [Action::Insert]);
}

#[test]
fn it_inserts_where_its_end_only_keeps_the_text_in_history() {
    let changed = edited(&factory(PostProcessMode::Always), |exit, end| {
        end?;
        steps(exit, |steps| {
            steps.retain(|step| {
                !matches!(
                    step.action,
                    Action::Insert | Action::TypeText | Action::SendKey
                )
            })
        })
    });
    assert_eq!(delivered(&by_the_button(&changed)), [Action::Insert]);
}

#[test]
fn without_an_end_shortcut_s_exit_it_follows_the_command_from_outside() {
    // What the command does is what the workflow still says of an end no
    // held key takes.
    let stored = factory(PostProcessMode::Always);
    let changed = edited(&stored, |exit, end| match (&exit.on, end) {
        (On::Command, Some(_)) => steps(exit, |steps| steps.retain(|step| !post_processes(step))),
        (_, Some(EndChoice::Key(_))) => Some(Edit::RemoveExit {
            exit: exit.id.clone(),
        }),
        // The hold shortcut shares its steps with the command.
        (_, Some(EndChoice::Held(_))) => {
            steps(exit, |steps| steps.retain(|step| !post_processes(step)))
        }
        _ => None,
    });
    let snapshot = by_the_button(&changed);
    assert!(!snapshot.post_process);
    assert_eq!(delivered(&snapshot), [Action::Insert]);
}

#[test]
fn it_checks_the_names_as_the_end_it_takes() {
    let stored = AppSettings {
        word_list_llm_check: false,
        ..builtin(PostProcessMode::WithInstructionKey)
    };
    let changed = edited(&stored, |exit, end| {
        end?;
        steps(exit, |steps| {
            let at = steps
                .iter()
                .position(|step| step.action == Action::Recognize)
                .expect("an end recognizes");
            if !steps.iter().any(post_processes) {
                steps.insert(at + 1, Step::of(Action::CheckNames));
            }
        })
    });
    let snapshot = by_the_button(&changed);
    assert!(!snapshot.post_process);
    assert!(snapshot.values.word_list_llm_check);
}

// ---- As a press of the recording's own key, by no key ----------------------

/// The end "Copy Last Transcript" and the service "End Dictation" take in
/// `settings` for a recording its first start shortcut began, as the
/// coordinator hands it over (`EndChoice::by_no_key`).
fn as_start(settings: &AppSettings) -> EndChoice {
    let values = ProfileValues::from_settings(settings);
    let service = crate::start_keys::service_end(&values, false).expect("a start shortcut");
    let binding = crate::start_keys::start_binding_id(&settings.start_keys[0].id);
    assert_eq!(
        crate::start_keys::end_as_press(&binding),
        Some(service.clone())
    );
    service.by_no_key()
}

fn without_post_processing(exit: &Exit, _: Option<&EndChoice>) -> Option<Edit> {
    steps(exit, |steps| steps.retain(|step| !post_processes(step)))
}

#[test]
fn as_a_press_of_its_start_shortcut_it_does_as_before_with_the_lists_workflow() {
    for mode in MODES {
        for stored in [factory(mode), builtin(mode)] {
            let first = &stored.end_keys[0];
            for spoken in [false, true] {
                let snapshot = ended(&stored, as_start(&stored), spoken);
                assert_eq!(
                    snapshot.post_process,
                    wants_post_processing(&snapshot.values, spoken, first.post_processes),
                    "{mode:?} {spoken}"
                );
                assert_eq!(&snapshot.end, first);
                assert_eq!(snapshot.carried, None);
            }
        }
    }
}

#[test]
fn as_a_press_of_its_start_shortcut_it_follows_that_key_s_exit() {
    for stored in [
        factory(PostProcessMode::Always),
        builtin(PostProcessMode::Always),
    ] {
        for spoken in [false, true] {
            let changed = edited(&stored, without_post_processing);
            let snapshot = ended(&changed, as_start(&changed), spoken);
            assert!(!snapshot.post_process, "{spoken}");
            // Its own text after it, as before: macOS's built-in end has one.
            let appends = !stored.end_keys[0].append_text.is_empty();
            let mut expected = vec![Action::Insert];
            expected.extend(appends.then_some(Action::TypeText));
            assert_eq!(delivered(&snapshot), expected);
            // The entry stays its own: History names it as before.
            assert_eq!(snapshot.end, stored.end_keys[0]);

            let changed = edited(&stored, |exit, end| end.map(|_| no_context(exit)));
            let snapshot = ended(&changed, as_start(&changed), spoken);
            assert!(snapshot.post_process, "{spoken}");
            assert!(!snapshot.pieces_go(), "{spoken}");
        }
    }
}

/// Changed elsewhere, it still does as its start shortcut's own end does.
#[test]
fn a_change_elsewhere_changes_nothing_for_it() {
    for mode in MODES {
        for stored in [factory(mode), builtin(mode)] {
            let changed = changed_elsewhere(&stored);
            for spoken in [false, true] {
                let now = ended(&changed, as_start(&changed), spoken);
                let before = ended(&stored, as_start(&stored), spoken);
                assert_eq!(now.post_process, before.post_process, "{mode:?} {spoken}");
                assert_eq!(now.pieces_go(), before.pieces_go(), "{mode:?} {spoken}");
                assert_eq!(now.with_context, before.with_context, "{mode:?} {spoken}");
                assert_eq!(now.end, before.end, "{mode:?} {spoken}");
            }
        }
    }
}

/// Without its own key's exit the next end shortcut's counts.
#[test]
fn without_its_key_s_exit_it_follows_the_next_end_shortcut() {
    let mut settings = crate::settings::get_default_settings();
    settings.end_keys.push(EndKey {
        id: "end_1795307930035".to_string(),
        shortcut: "ctrl+e".to_string(),
        ..EndKey::default()
    });
    // It begins one too: an end alone doesn't run on Linux.
    settings.start_keys.push(StartKey {
        id: "start_1795307930036".to_string(),
        shortcut: "ctrl+e".to_string(),
    });
    settings.post_process_mode = PostProcessMode::Always;
    let stored = as_held(settings);
    let first = first_end(&stored);
    let changed = edited(&stored, |exit, end| match end {
        Some(end) if *end == first => Some(Edit::RemoveExit {
            exit: exit.id.clone(),
        }),
        Some(EndChoice::Key(_)) => without_post_processing(exit, None),
        _ => None,
    });
    let snapshot = ended(&changed, as_start(&changed), false);
    assert!(!snapshot.post_process);
}

/// Where no end shortcut has an exit, the command from outside; the hold
/// shortcut on the same combination shares its steps with it.
#[test]
fn without_an_end_shortcut_s_exit_it_follows_the_command_from_outside_too() {
    let stored = factory(PostProcessMode::Always);
    let changed = edited(&stored, |exit, end| match end {
        Some(EndChoice::Key(_)) => Some(Edit::RemoveExit {
            exit: exit.id.clone(),
        }),
        Some(EndChoice::Held(_)) => without_post_processing(exit, None),
        _ => None,
    });
    let snapshot = ended(&changed, as_start(&changed), false);
    assert!(!snapshot.post_process);
}

/// The text its end appends goes along as before, its key doesn't.
#[test]
fn it_presses_no_key_after_the_text_its_end_appends() {
    let mut settings = crate::settings::get_default_settings();
    settings.end_keys[0].append_text = " (sent)".to_string();
    settings.post_process_mode = PostProcessMode::Always;
    let changed = edited(&as_held(settings), |exit, end| {
        end?;
        steps(exit, |steps| {
            steps.retain(|step| !post_processes(step));
            steps.push(Step::with_key(Action::SendKey, "Enter"));
        })
    });
    let snapshot = ended(&changed, as_start(&changed), false);
    assert_eq!(delivered(&snapshot), [Action::Insert, Action::TypeText]);
    assert!(snapshot
        .carried
        .as_ref()
        .unwrap()
        .contains(&Step::type_text(" (sent)")));
}

/// The ends that name post-processing keep their meaning: the service and
/// the command after an instruction shortcut without an instruction.
#[test]
fn the_service_that_names_post_processing_keeps_its_meaning() {
    let stored = factory(PostProcessMode::Always);
    let changed = edited(&stored, |exit, end| match end {
        Some(EndChoice::AfterInstructionKey(_)) => None,
        _ => without_post_processing(exit, end),
    });
    let values = ProfileValues::from_settings(&changed);
    let named = crate::start_keys::service_end(&values, true).unwrap();
    assert_eq!(named.clone().by_no_key(), named);
    assert!(ended(&changed, named, false).post_process);
    // The plain one, after a spoken instruction too, isn't it.
    assert!(!ended(&changed, as_start(&changed), false).post_process);
    assert!(!ended(&changed, as_start(&changed), true).post_process);
}

#[test]
fn as_a_press_of_its_start_shortcut_it_checks_the_names_as_that_key_s_end() {
    let stored = AppSettings {
        word_list_llm_check: false,
        ..factory(PostProcessMode::Always)
    };
    let changed = edited(&stored, |exit, end| {
        end?;
        steps(exit, |steps| {
            steps.retain(|step| !post_processes(step));
            let at = steps
                .iter()
                .position(|step| step.action == Action::Recognize)
                .expect("an end recognizes");
            steps.insert(at + 1, Step::of(Action::CheckNames));
        })
    });
    let snapshot = ended(&changed, as_start(&changed), false);
    assert!(!snapshot.post_process);
    assert!(snapshot.values.word_list_llm_check);
}

/// The page shows and changes the exits of keys; a command's own exit it
/// can't. So the copy follows the box of its key, and so does
/// `--toggle-transcription`, which ends a recording as the same press
/// (`command_end_tests`).
#[test]
fn it_follows_its_key_s_exit_as_the_command_does() {
    let stored = builtin(PostProcessMode::Always);
    let keys_only = edited(&stored, |exit, end| {
        end.filter(|_| exit.on != On::Command)?;
        steps(exit, |steps| {
            steps.retain(|step| *step != Step::of(Action::PostProcess))
        })
    });
    let copy = as_start(&keys_only);
    assert!(!ended(&keys_only, copy.clone(), false).post_process);
    let EndChoice::ByNoKey(command) = copy else {
        panic!("an end no key made");
    };
    assert!(!ended(&keys_only, *command, false).post_process);
}

/// What is stored after each key's box that ends a recording got a text of its
/// own after what it does, one after the other, as the page changes them: each
/// has an end of its own then (`edit::of_end`).
fn one_box_after_the_other(stored: &AppSettings) -> Vec<AppSettings> {
    let made = crate::workflow::from_lists(
        &ProfileValues::from_settings(stored),
        stored.hold_threshold_ms,
        KeyPlatform::current(),
        stored.keyboard_implementation,
    );
    let ends = |exit: &&Exit| matches!(made.origins.get(&exit.id), Some(Origin::Ends(_)));
    let exits = made.workflow.exits.iter().filter(ends);
    let boxes = exits.filter(|exit| exit.on != On::Command);
    let mut settings = stored.clone();
    let after = |exit: &Exit| {
        let mut steps = exit.steps.clone();
        steps.push(Step::type_text("!"));
        let exit = exit.id.clone();
        crate::workflow::stored::edit_layer(
            &mut settings,
            DEFAULT_PROFILE_ID,
            &Edit::SetStepsOfEnd { exit, steps },
            KeyPlatform::current(),
        )
        .expect("the page takes the change");
        crate::workflow::stored::settle(&mut settings, KeyPlatform::current(), None);
        settings.clone()
    };
    boxes.map(after).collect()
}

/// The first change of a box, and every further one, leaves the
/// post-processing to a dictation no box ends: once no key's box stands for
/// the end it takes any more, those that did still say it, not the box of
/// another end, such as a new installation's hold, which inserts as spoken.
#[test]
fn it_post_processes_on_once_each_box_is_changed_for_itself() {
    let mut asked = 0;
    for mode in MODES {
        for stored in [factory(mode), builtin(mode)] {
            let before = changed_elsewhere(&stored);
            for (changed, settings) in one_box_after_the_other(&stored).iter().enumerate() {
                for spoken in [false, true] {
                    let what = format!("{mode:?}, {changed} boxes on, {spoken}");
                    let of = |end: EndChoice| {
                        let was = ended(&before, end.clone(), spoken);
                        (was, ended(settings, end, spoken))
                    };
                    let (was, button) = of(EndChoice::InsertOnly);
                    assert_eq!(button.post_process, was.post_process, "Insert: {what}");
                    assert_eq!(delivered(&button), [Action::Insert]);
                    asked += usize::from(button.post_process);
                    let (was, copy) = of(as_start(settings));
                    assert_eq!(copy.post_process, was.post_process, "Copy: {what}");
                    assert_eq!(copy.end, was.end);
                }
            }
        }
    }
    assert!(asked > 0);
}

/// The command from outside, whose box nobody changed, ends a recording as
/// before.
#[test]
fn the_command_does_as_before_once_each_box_is_changed_for_itself() {
    for mode in MODES {
        for stored in [factory(mode), builtin(mode)] {
            let values = ProfileValues::from_settings(&stored);
            let (_, end) = crate::start_keys::remote_toggle(&values, false).unwrap();
            let before = ended(&stored, end.clone(), false);
            for settings in one_box_after_the_other(&stored) {
                let now = ended(&settings, end.clone(), false);
                assert_eq!(now.post_process, before.post_process, "{mode:?}");
                assert_eq!(delivered(&now), delivered(&before), "{mode:?}");
            }
        }
    }
}

/// A recording a hold shortcut began: as its release, which no key made.
#[test]
fn for_a_held_recording_it_follows_the_hold_shortcut_s_exit() {
    let stored = factory(PostProcessMode::Always);
    let hold = EndChoice::Held(stored.hold_keys[0].id.clone());
    let changed = edited(&stored, |exit, end| {
        (end == Some(&hold))
            .then(|| without_post_processing(exit, end))
            .flatten()
    });
    let copy = hold.clone().by_no_key();
    assert!(!ended(&changed, copy.clone(), false).post_process);
    assert!(ended(&changed, as_start(&changed), false).post_process);
    // As before with the lists' workflow.
    assert!(ended(&stored, copy, false).post_process);
}
