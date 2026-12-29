//! The operations on a workflow: each one, its refusals with their
//! sentences' codes, undo, and random sequences of them that never leave a
//! workflow the checks refuse.

use serde_json::json;

use super::*;
use crate::append_text::KeyPlatform;
use crate::profiles::ProfileValues;
use crate::settings::{KeyboardImplementation, SystemFacts};
use crate::workflow::tests::random_lists::Numbers;
use crate::workflow::{
    errors, from_lists, Action, After, RuleOverride, Step, TOGGLE, TOGGLE_POST_PROCESS,
};

const SYSTEMS: [KeyPlatform; 3] = [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux];
const LIBRARIES: [KeyboardImplementation; 2] = [
    KeyboardImplementation::HandyKeys,
    KeyboardImplementation::Tauri,
];

/// The factory's values on `platform`.
fn factory(platform: KeyPlatform) -> ProfileValues {
    let facts = SystemFacts {
        platform: Some(platform),
        ..SystemFacts::default()
    };
    crate::settings::loaded_for(&facts, json!({}))
        .default_values
        .unwrap()
}

/// The factory's workflow on macOS with handy-keys, and its context.
fn on_macos() -> (Made, CheckContext) {
    made_on(KeyPlatform::Macos, KeyboardImplementation::HandyKeys)
}

fn made_on(platform: KeyPlatform, library: KeyboardImplementation) -> (Made, CheckContext) {
    (
        from_lists(&factory(platform), 300, platform, library),
        CheckContext::new(platform, library),
    )
}

fn run(made: &Made, checks: &CheckContext, edit: Edit) -> Result<Edited, Refused> {
    let context = EditContext {
        checks: checks.clone(),
        lists: made,
    };
    apply(&made.workflow, &edit, &context)
}

/// The exit of `workflow` that `find` names.
fn exit_where(workflow: &Workflow, find: impl Fn(&Exit) -> bool) -> &Exit {
    workflow.exits.iter().find(|exit| find(exit)).unwrap()
}

/// The press that ends a recording that runs on.
fn press_end(workflow: &Workflow) -> &Exit {
    exit_where(workflow, |exit| {
        exit.on == On::Press
            && exit.from != REST
            && crate::workflow::complete::testing::rests(&workflow.exits, exit.to)
            && exit.steps.first().map(|step| &step.action) == Some(&Action::StopRecording)
    })
}

fn passes(workflow: &Workflow, checks: &CheckContext) {
    let problems = check(workflow, checks);
    assert!(errors(&problems).is_empty(), "{problems:?}");
}

// ---- An exit's key and event ------------------------------------------------

#[test]
fn an_exits_key_changes_and_the_workflow_still_passes() {
    let (made, checks) = on_macos();
    let end = press_end(&made.workflow).clone();
    let edited = run(
        &made,
        &checks,
        Edit::SetEvent {
            exit: end.id.clone(),
            on: On::Press,
            keys: Some("f5".to_string()),
        },
    )
    .unwrap();
    assert_eq!(edited.told, Told::Changed);
    let now = exit_where(&edited.workflow, |exit| exit.id == end.id);
    assert_eq!(now.keys.as_deref(), Some("f5"));
    passes(&edited.workflow, &checks);
}

#[test]
fn a_key_another_exit_of_its_circle_has_is_refused_and_nothing_changes() {
    let (made, checks) = on_macos();
    let end = press_end(&made.workflow).clone();
    // Another press in the same circle (the hold key's, which does nothing).
    let other = exit_where(&made.workflow, |exit| {
        exit.from == end.from && exit.on == On::Press && exit.id != end.id
    })
    .clone();
    let refused = run(
        &made,
        &checks,
        Edit::SetEvent {
            exit: end.id.clone(),
            on: On::Press,
            keys: other.keys.clone(),
        },
    )
    .unwrap_err();
    assert_eq!(refused.code, "breaks:key-twice");
}

#[test]
fn modifier_keys_beyond_ctrl_and_shift_with_their_sides_and_fn_are_keys_like_any() {
    let (made, checks) = on_macos();
    let end = press_end(&made.workflow).clone();
    for keys in [
        "option+return",
        "option_right+return",
        "command+k",
        "command_left+shift_right+k",
        "fn+f1",
        "ctrl_right+return",
    ] {
        let edited = run(
            &made,
            &checks,
            Edit::SetEvent {
                exit: end.id.clone(),
                on: On::Press,
                keys: Some(keys.to_string()),
            },
        )
        .unwrap_or_else(|refused| panic!("{keys}: {refused}"));
        passes(&edited.workflow, &checks);
    }
    // A key that doesn't read is refused.
    let refused = run(
        &made,
        &checks,
        Edit::SetEvent {
            exit: end.id.clone(),
            on: On::Press,
            keys: Some("ctrl+nokey".to_string()),
        },
    )
    .unwrap_err();
    assert_eq!(refused.code, "breaks:unreadable-key");
}

#[test]
fn a_release_of_a_key_that_isnt_down_is_refused() {
    let (made, checks) = on_macos();
    let end = press_end(&made.workflow).clone();
    let refused = run(
        &made,
        &checks,
        Edit::SetEvent {
            exit: end.id,
            on: On::Release,
            keys: Some("f9".to_string()),
        },
    )
    .unwrap_err();
    assert!(refused.code.starts_with("breaks:"), "{refused}");
    assert!(refused.code.contains("release-without-press"), "{refused}");
}

#[test]
fn a_key_renamed_changes_in_every_exit_that_names_it() {
    let (made, checks) = on_macos();
    let start = exit_where(&made.workflow, |exit| {
        exit.from == REST
            && exit.on == On::Press
            && exit.steps.first().map(|step| &step.action) == Some(&Action::StartRecording)
    })
    .keys
    .clone()
    .unwrap();
    let edited = run(
        &made,
        &checks,
        Edit::RenameKey {
            from: start.clone(),
            to: "ctrl+option+d".to_string(),
        },
    )
    .unwrap();
    let before = crate::workflow::complete::whole(&made.workflow)
        .exits
        .iter()
        .filter(|exit| exit.keys.as_deref() == Some(&start))
        .count();
    assert!(before >= 3, "press, release and time: {before}");
    let after = edited
        .workflow
        .exits
        .iter()
        .filter(|exit| exit.keys.as_deref() == Some("ctrl+option+d"))
        .count();
    assert_eq!(after, before);
    passes(&edited.workflow, &checks);
    let refused = run(
        &made,
        &checks,
        Edit::RenameKey {
            from: "f13".to_string(),
            to: "f14".to_string(),
        },
    )
    .unwrap_err();
    assert_eq!(refused.code, "key-not-found:f13");
}

// ---- The commands from outside ---------------------------------------------

#[test]
fn a_command_from_outside_is_an_exit_like_any_other() {
    let (made, checks) = on_macos();
    let toggles: Vec<&Exit> = made
        .workflow
        .exits
        .iter()
        .filter(|exit| exit.on == On::Command && exit.keys.as_deref() == Some(TOGGLE_POST_PROCESS))
        .collect();
    // Every command toggling with post-processing removed.
    let edited = run(
        &made,
        &checks,
        Edit::Several {
            edits: toggles
                .iter()
                .map(|exit| Edit::RemoveExit {
                    exit: exit.id.clone(),
                })
                .collect(),
        },
    )
    .unwrap();
    assert!(edited
        .workflow
        .exits
        .iter()
        .all(|exit| exit.keys.as_deref() != Some(TOGGLE_POST_PROCESS)));
    passes(&edited.workflow, &checks);
    // A command this version doesn't know is refused.
    let toggle = exit_where(&made.workflow, |exit| {
        exit.on == On::Command && exit.keys.as_deref() == Some(TOGGLE)
    });
    let refused = run(
        &made,
        &checks,
        Edit::SetEvent {
            exit: toggle.id.clone(),
            on: On::Command,
            keys: Some("toggle_twice".to_string()),
        },
    )
    .unwrap_err();
    assert_eq!(refused.code, "breaks:unknown-command");
}

// ---- Steps, their values and the pieces ---------------------------------------

#[test]
fn an_exits_steps_change_with_values_of_their_own_and_a_wrong_order_is_refused() {
    use crate::workflow::tests::step_values::other_than;
    let (made, checks) = on_macos();
    let end = press_end(&made.workflow).clone();
    // A value of its own on a step it has: taken.
    let layer = factory(KeyPlatform::Macos);
    let (name, index) = crate::workflow::PARAMETERS
        .iter()
        .find_map(|parameter| {
            end.steps
                .iter()
                .position(|step| {
                    parameter.actions.contains(&step.action) && step.action != Action::StopRecording
                })
                .map(|index| (parameter.name, index))
        })
        .expect("a value the end's steps run with");
    let mut steps = end.steps.clone();
    steps[index]
        .values
        .insert(name.to_string(), other_than(&layer, name));
    let edited = run(
        &made,
        &checks,
        Edit::SetSteps {
            exit: end.id.clone(),
            steps: steps.clone(),
        },
    )
    .unwrap();
    assert_eq!(
        exit_where(&edited.workflow, |exit| exit.id == end.id).steps,
        steps
    );
    passes(&edited.workflow, &checks);
    // A text, a key and post-processing its entry doesn't have: the end
    // carries them out (`carried_out`), post-processing right after the
    // recognition.
    let recognized = end
        .steps
        .iter()
        .position(|step| step.action == Action::Recognize)
        .expect("an end recognizes");
    let mut more = end.steps.clone();
    more.push(Step::type_text("!"));
    more.push(Step::with_key(Action::SendKey, "Enter"));
    let mut post = Step::of(Action::PostProcess);
    post.earlier_dictations = Some(true);
    more.insert(recognized + 1, post.clone());
    let edited = run(
        &made,
        &checks,
        Edit::SetSteps {
            exit: end.id.clone(),
            steps: more.clone(),
        },
    )
    .unwrap();
    assert_eq!(
        exit_where(&edited.workflow, |exit| exit.id == end.id).steps,
        more
    );
    // Post-processing elsewhere, after History: refused.
    let mut late = end.steps.clone();
    let history = late
        .iter()
        .position(|step| step.action == Action::History)
        .expect("an end keeps an entry");
    late.insert(history + 1, post.clone());
    let refused = run(
        &made,
        &checks,
        Edit::SetSteps {
            exit: end.id.clone(),
            steps: late,
        },
    )
    .unwrap_err();
    assert_eq!(refused.code, format!("post-process-place:{}", end.id));
    // Post-processing in a profile that never post-processes: refused.
    let mut never = checks.clone();
    never.never_post_processes = true;
    let mut with_post = end.steps.clone();
    with_post.insert(recognized + 1, post);
    let refused = run(
        &made,
        &never,
        Edit::SetSteps {
            exit: end.id.clone(),
            steps: with_post,
        },
    )
    .unwrap_err();
    assert_eq!(refused.code, format!("post-process-never:{}", end.id));
    // The text inserted before the entry is kept: the end can't do that.
    let mut early = end.steps.clone();
    let insert = early
        .iter()
        .position(|step| step.action == Action::Insert)
        .expect("an end inserts");
    let step = early.remove(insert);
    early.insert(recognized + 1, step);
    let refused = run(
        &made,
        &checks,
        Edit::SetSteps {
            exit: end.id.clone(),
            steps: early,
        },
    )
    .unwrap_err();
    assert!(
        refused.code == format!("steps-not-carried-out:{}", end.id)
            || refused.code.starts_with("breaks:"),
        "{refused:?}"
    );
    // Recognized before it stopped: refused.
    let mut wrong = end.steps.clone();
    wrong.swap(0, 1);
    let refused = run(
        &made,
        &checks,
        Edit::SetSteps {
            exit: end.id.clone(),
            steps: wrong,
        },
    )
    .unwrap_err();
    assert_eq!(refused.code, "breaks:step-needs");
    // A value of a step the workflow doesn't know: refused.
    let mut unknown = end.steps.clone();
    unknown[1]
        .values
        .insert("no_such_value".to_string(), json!(true));
    let refused = run(
        &made,
        &checks,
        Edit::SetSteps {
            exit: end.id,
            steps: unknown,
        },
    )
    .unwrap_err();
    assert_eq!(refused.code, "breaks:unknown-step-value");
}

#[test]
fn an_end_that_starts_a_recording_instead_stands_for_nothing_and_is_refused() {
    let (made, checks) = on_macos();
    let end = press_end(&made.workflow).clone();
    // A key at rest that ends a recording that doesn't run fails the
    // checks; one that starts where an end stood can't be carried out.
    let start = exit_where(&made.workflow, |exit| {
        exit.from == REST && exit.on == On::Press
    })
    .clone();
    let refused = run(
        &made,
        &checks,
        Edit::Several {
            edits: vec![
                Edit::SetEvent {
                    exit: start.id.clone(),
                    on: On::Press,
                    keys: Some("f6".to_string()),
                },
                Edit::SetSteps {
                    exit: start.id.clone(),
                    steps: end.steps.clone(),
                },
            ],
        },
    )
    .unwrap_err();
    assert!(refused.code.starts_with("breaks:"), "{refused}");
}

#[test]
fn an_exits_rule_for_the_pieces_changes() {
    let (made, checks) = on_macos();
    let end = press_end(&made.workflow).clone();
    let pieces = PiecesOverride {
        text: Some(RuleOverride {
            along: Some(false),
            after: Some(After::Kept),
            extra: Default::default(),
        }),
        ..PiecesOverride::default()
    };
    let edited = run(
        &made,
        &checks,
        Edit::SetPieces {
            exit: end.id.clone(),
            pieces: Some(pieces.clone()),
        },
    )
    .unwrap();
    let now = exit_where(&edited.workflow, |exit| exit.id == end.id);
    assert_eq!(now.pieces, Some(pieces));
    assert!(!edited.workflow.pieces_of(now).text.along);
}

// ---- The target, exits added and removed --------------------------------------

#[test]
fn a_target_that_isnt_there_or_leaves_a_recording_running_is_refused() {
    let (made, checks) = on_macos();
    let end = press_end(&made.workflow).clone();
    let refused = run(
        &made,
        &checks,
        Edit::SetTarget {
            exit: end.id.clone(),
            to: Target::Circle(99),
        },
    )
    .unwrap_err();
    assert_eq!(refused.code, "circle-not-found:99");
    // A start that leads to rest leaves the recording running.
    let start = exit_where(&made.workflow, |exit| {
        exit.from == REST && exit.on == On::Press
    });
    let refused = run(
        &made,
        &checks,
        Edit::SetTarget {
            exit: start.id.clone(),
            to: Target::Circle(REST),
        },
    )
    .unwrap_err();
    assert!(refused.code.starts_with("breaks:"), "{refused}");
}

#[test]
fn a_press_into_a_new_circle_is_continued_later_and_goes_in_with_a_way_back_too() {
    let (made, checks) = on_macos();
    let end = press_end(&made.workflow).clone();
    let highest = *made.workflow.circle_numbers().iter().max().unwrap();
    // F7 in the running recording leads to a new circle, from which F8 ends.
    let into = Edit::AddExit {
        from: Target::Circle(end.from),
        on: On::Press,
        keys: Some("f7".to_string()),
        ms: None,
        to: Target::New(0),
        steps: vec![],
        like: None,
    };
    let begun = run(&made, &checks, into.clone()).unwrap();
    passes(&begun.workflow, &checks);
    let dead = Problem::NoWayToRest {
        circle: highest + 1,
    };
    assert!(check(&begun.workflow, &checks).contains(&dead));
    let back = Edit::AddExit {
        from: Target::New(0),
        on: On::Press,
        keys: Some("f8".to_string()),
        ms: None,
        to: Target::Circle(REST),
        steps: end.steps.clone(),
        like: Some(end.id.clone()),
    };
    let edited = run(
        &made,
        &checks,
        Edit::Several {
            edits: vec![into, back],
        },
    )
    .unwrap();
    assert_eq!(edited.told, Told::Changed);
    passes(&edited.workflow, &checks);
    let added: Vec<&Exit> = edited
        .workflow
        .exits
        .iter()
        .filter(|exit| exit.id.starts_with('w'))
        .collect();
    assert_eq!(added.len(), 2);
    assert_eq!(added[0].to, highest + 1);
    assert_eq!(added[1].from, highest + 1);
    assert_eq!(added[1].extra.get(LIKE), Some(&json!(end.id)));
    // The end added like the factory's end ends as it does.
    let origins = origins_of(&edited.workflow, &made);
    assert_eq!(origins.get(&added[1].id), made.origins.get(&end.id));
    assert!(nameable(&edited.workflow, &made).is_ok());
}

#[test]
fn an_end_added_like_no_other_is_an_end_of_its_own() {
    let (made, checks) = on_macos();
    let end = press_end(&made.workflow).clone();
    let edited = run(
        &made,
        &checks,
        Edit::AddExit {
            from: Target::Circle(end.from),
            on: On::Press,
            keys: Some("f7".to_string()),
            ms: None,
            to: Target::Circle(REST),
            steps: end.steps.clone(),
            like: None,
        },
    )
    .unwrap();
    passes(&edited.workflow, &checks);
    assert_eq!(
        origins_of(&edited.workflow, &made).get("w1"),
        Some(&Origin::Ends(EndChoice::OfBox("w1".to_string())))
    );
    // The end there is stays the lists'.
    assert_eq!(
        origins_of(&edited.workflow, &made).get(&end.id),
        made.origins.get(&end.id)
    );
}

#[test]
fn a_start_added_at_rest_starts_under_a_binding_of_its_own() {
    let (made, checks) = on_macos();
    let end = press_end(&made.workflow).clone();
    let edited = run(
        &made,
        &checks,
        Edit::AddExit {
            from: Target::Circle(REST),
            on: On::Press,
            keys: Some("f6".to_string()),
            ms: None,
            to: Target::Circle(end.from),
            steps: vec![Step::of(Action::StartRecording)],
            like: None,
        },
    )
    .unwrap();
    passes(&edited.workflow, &checks);
    assert_eq!(
        origins_of(&edited.workflow, &made).get("w1"),
        Some(&Origin::Starts {
            binding_id: "workflow:w1".to_string()
        })
    );
}

#[test]
fn a_circle_that_loses_its_last_way_in_goes_with_what_only_it_reached_and_undo_brings_it_back() {
    let (made, checks) = on_macos();
    // The time exit of the start key's hold: the only way into its circle.
    let time = exit_where(&made.workflow, |exit| {
        exit.on == On::Time
            && made
                .workflow
                .exits
                .iter()
                .filter(|other| other.to == exit.to)
                .count()
                == 1
    })
    .clone();
    let leaving: Vec<String> = made
        .workflow
        .exits_from(time.to)
        .map(|exit| exit.id.clone())
        .collect();
    assert!(!leaving.is_empty());
    let edited = run(
        &made,
        &checks,
        Edit::RemoveExit {
            exit: time.id.clone(),
        },
    )
    .unwrap();
    assert_eq!(
        edited.told,
        Told::RemovedWith {
            circles: vec![time.to],
            exits: leaving,
            by_command: ByCommand::default(),
        }
    );
    passes(&edited.workflow, &checks);
    // Undo: the workflow before, whole.
    let context = EditContext {
        checks: checks.clone(),
        lists: &made,
    };
    let undone = apply(
        &edited.workflow,
        &Edit::Replace {
            workflow: made.workflow.to_json(),
            entries: vec![],
            follows: false,
            noted: Default::default(),
        },
        &context,
    )
    .unwrap();
    assert_eq!(bare(&undone.workflow), made.workflow);
    assert_eq!(undone.told, Told::Changed);
    let missing = run(
        &made,
        &checks,
        Edit::RemoveExit {
            exit: "nowhere".to_string(),
        },
    )
    .unwrap_err();
    assert_eq!(missing.code, "exit-not-found:nowhere");
}

#[test]
fn a_workflow_that_doesnt_read_is_no_undo() {
    let (made, checks) = on_macos();
    let refused = run(
        &made,
        &checks,
        Edit::Replace {
            workflow: json!({ "format": 1, "exits": "none" }),
            entries: vec![],
            follows: false,
            noted: Default::default(),
        },
    )
    .unwrap_err();
    assert!(refused.code.starts_with("unreadable:"), "{refused}");
}

// ---- The time ---------------------------------------------------------------

#[test]
fn the_hold_time_goes_from_50_to_3000_ms_and_says_so_otherwise() {
    let (made, checks) = on_macos();
    for ms in [HOLD_MS_MIN, 300, HOLD_MS_MAX] {
        let edited = run(&made, &checks, Edit::SetHoldMs { ms }).unwrap();
        assert_eq!(edited.workflow.hold_ms, ms);
    }
    for ms in [0, HOLD_MS_MIN - 1, HOLD_MS_MAX + 1] {
        let refused = run(&made, &checks, Edit::SetHoldMs { ms }).unwrap_err();
        assert_eq!(refused.code, "hold-time-out-of-range:50-3000", "{ms}");
    }
    assert_eq!(
        run(&made, &checks, Edit::SetHoldMs { ms: 300 })
            .unwrap()
            .told,
        Told::Unchanged
    );
}

#[test]
fn undo_takes_no_hold_time_the_page_doesnt_take_but_one_the_workflow_had() {
    let (made, checks) = on_macos();
    let time = exit_where(&made.workflow, |exit| exit.on == On::Time).clone();
    let with = |hold_ms: u64, exit_ms: Option<u64>| {
        let mut workflow = made.workflow.clone();
        workflow.hold_ms = hold_ms;
        workflow
            .exits
            .iter_mut()
            .find(|exit| exit.id == time.id)
            .unwrap()
            .ms = exit_ms;
        Edit::Replace {
            workflow: workflow.to_json(),
            entries: vec![],
            follows: false,
            noted: Default::default(),
        }
    };
    for (hold_ms, exit_ms) in [(10, None), (5000, None), (300, Some(4000)), (300, Some(1))] {
        let refused = run(&made, &checks, with(hold_ms, exit_ms)).unwrap_err();
        assert_eq!(
            refused.code, "hold-time-out-of-range:50-3000",
            "{hold_ms} {exit_ms:?}"
        );
    }
    assert!(run(&made, &checks, with(800, Some(2000))).is_ok());
    // A workflow made from a hold time outside the page's range (the
    // settings hold it so) comes back with it.
    let lists = from_lists(
        &factory(KeyPlatform::Macos),
        20,
        KeyPlatform::Macos,
        KeyboardImplementation::HandyKeys,
    );
    let changed = run(&lists, &checks, Edit::SetHoldMs { ms: 400 }).unwrap();
    let context = EditContext {
        checks: checks.clone(),
        lists: &lists,
    };
    let back = apply(
        &changed.workflow,
        &Edit::Replace {
            workflow: lists.workflow.to_json(),
            entries: vec![],
            follows: false,
            noted: Default::default(),
        },
        &context,
    )
    .unwrap();
    assert_eq!(back.workflow.hold_ms, 20);
}

#[test]
fn a_time_exit_has_a_time_of_its_own_and_no_other_exit_has_one() {
    let (made, checks) = on_macos();
    let time = exit_where(&made.workflow, |exit| exit.on == On::Time).clone();
    let edited = run(
        &made,
        &checks,
        Edit::SetExitMs {
            exit: time.id.clone(),
            ms: Some(800),
        },
    )
    .unwrap();
    let now = exit_where(&edited.workflow, |exit| exit.id == time.id);
    assert_eq!(edited.workflow.hold_ms_of(now), 800);
    let refused = run(
        &made,
        &checks,
        Edit::SetExitMs {
            exit: time.id.clone(),
            ms: Some(4000),
        },
    )
    .unwrap_err();
    assert_eq!(refused.code, "hold-time-out-of-range:50-3000");
    let end = press_end(&made.workflow);
    let refused = run(
        &made,
        &checks,
        Edit::SetExitMs {
            exit: end.id.clone(),
            ms: Some(800),
        },
    )
    .unwrap_err();
    assert_eq!(refused.code, format!("ms-only-for-time:{}", end.id));
}

// ---- Random sequences --------------------------------------------------------

/// One operation at random on `workflow`.
fn random_edit(numbers: &mut Numbers, workflow: &Workflow) -> Edit {
    const KEYS: [&str; 10] = [
        "f5",
        "ctrl+space",
        "option+return",
        "command_right+k",
        "shift+tab",
        "return",
        "fn+f1",
        "ctrl+alt+space",
        "space",
        "nokey",
    ];
    let pick_exit = |numbers: &mut Numbers| {
        workflow.exits[numbers.below(workflow.exits.len())]
            .id
            .clone()
    };
    let circles = workflow.circle_numbers();
    let pick_circle = |numbers: &mut Numbers| {
        if numbers.below(5) == 0 {
            Target::New(0)
        } else {
            Target::Circle(circles[numbers.below(circles.len())])
        }
    };
    let ons = [On::Press, On::Release, On::Time, On::Command];
    let key = |numbers: &mut Numbers| Some(KEYS[numbers.below(KEYS.len())].to_string());
    match numbers.below(10) {
        0 => Edit::SetEvent {
            exit: pick_exit(numbers),
            on: ons[numbers.below(4)].clone(),
            keys: key(numbers),
        },
        1 => Edit::RenameKey {
            from: KEYS[numbers.below(KEYS.len())].to_string(),
            to: KEYS[numbers.below(KEYS.len())].to_string(),
        },
        2 => {
            let from = pick_exit(numbers);
            let steps = workflow.exits[numbers.below(workflow.exits.len())]
                .steps
                .clone();
            Edit::SetSteps { exit: from, steps }
        }
        3 => Edit::SetTarget {
            exit: pick_exit(numbers),
            to: pick_circle(numbers),
        },
        4 => {
            let like = pick_exit(numbers);
            let model = workflow.exits.iter().find(|exit| exit.id == like).unwrap();
            Edit::AddExit {
                from: pick_circle(numbers),
                on: ons[numbers.below(4)].clone(),
                keys: key(numbers),
                ms: None,
                to: pick_circle(numbers),
                steps: model.steps.clone(),
                like: Some(like),
            }
        }
        5 | 6 => Edit::RemoveExit {
            exit: pick_exit(numbers),
        },
        7 => Edit::SetHoldMs {
            ms: [10, 50, 120, 300, 2999, 3001][numbers.below(6)],
        },
        8 => Edit::SetExitMs {
            exit: pick_exit(numbers),
            ms: Some([40, 200, 900][numbers.below(3)]),
        },
        _ => Edit::Several {
            edits: (0..2).map(|_| random_edit(numbers, workflow)).collect(),
        },
    }
}

#[test]
fn random_sequences_of_operations_never_store_a_workflow_the_checks_refuse() {
    let mut numbers = Numbers(0x5eed_2026_1220);
    let mut accepted = 0;
    let mut refused = 0;
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let (made, checks) = made_on(platform, library);
            passes(&made.workflow, &checks);
            let context = EditContext {
                checks: checks.clone(),
                lists: &made,
            };
            for _ in 0..12 {
                let mut workflow = made.workflow.clone();
                let mut undo = Vec::new();
                for _ in 0..25 {
                    if workflow.exits.is_empty() {
                        break;
                    }
                    let edit = random_edit(&mut numbers, &workflow);
                    match apply(&workflow, &edit, &context) {
                        Ok(edited) => {
                            accepted += 1;
                            let problems = check(&edited.workflow, &checks);
                            assert!(
                                errors(&problems).is_empty(),
                                "{platform:?} {library:?} {edit:?}: {problems:?}"
                            );
                            assert!(
                                nameable(&edited.workflow, &made).is_ok(),
                                "{platform:?} {library:?} {edit:?}"
                            );
                            undo.push(workflow.clone());
                            workflow = edited.workflow;
                        }
                        Err(_) => refused += 1,
                    }
                }
                // Undo, step by step, gives back every workflow before.
                while let Some(before) = undo.pop() {
                    let back = apply(
                        &workflow,
                        &Edit::Replace {
                            workflow: before.to_json(),
                            entries: vec![],
                            follows: false,
                            noted: Default::default(),
                        },
                        &context,
                    )
                    .unwrap();
                    assert_eq!(bare(&back.workflow), bare(&before));
                    workflow = back.workflow;
                }
                assert_eq!(bare(&workflow), made.workflow);
            }
        }
    }
    assert!(accepted > 100, "{accepted} accepted");
    assert!(refused > 100, "{refused} refused");
}

#[test]
fn an_edit_reads_from_its_json_form() {
    let edit: Edit = serde_json::from_value(json!({
        "op": "add_exit",
        "from": { "circle": 1 },
        "on": "press",
        "keys": "f7",
        "to": { "new": 0 }
    }))
    .unwrap();
    assert_eq!(
        edit,
        Edit::AddExit {
            from: Target::Circle(1),
            on: On::Press,
            keys: Some("f7".to_string()),
            ms: None,
            to: Target::New(0),
            steps: vec![],
            like: None,
        }
    );
    let told = serde_json::to_value(Told::RemovedWith {
        circles: vec![4],
        exits: vec!["x18".to_string()],
        by_command: ByCommand::default(),
    })
    .unwrap();
    assert_eq!(
        told,
        json!({ "kind": "removed_with", "circles": [4], "exits": ["x18"],
                "by_command": { "circles": [], "exits": [] } })
    );
}

#[test]
fn a_key_the_keyboard_library_doesnt_take_is_refused() {
    // Tauri's shortcuts take no Fn: a start moved to it would start
    // nothing. handy-keys takes it.
    for (library, taken) in [
        (KeyboardImplementation::Tauri, false),
        (KeyboardImplementation::HandyKeys, true),
    ] {
        let (made, checks) = made_on(KeyPlatform::Macos, library);
        let start = exit_where(&made.workflow, |exit| {
            exit.from == REST
                && exit.on == On::Press
                && exit.steps.first().map(|step| &step.action) == Some(&Action::StartRecording)
        })
        .clone();
        let result = run(
            &made,
            &checks,
            Edit::RenameKey {
                from: start.keys.clone().unwrap(),
                to: "fn+f10".to_string(),
            },
        );
        match taken {
            true => assert!(result.is_ok(), "{library:?}: {result:?}"),
            false => assert_eq!(
                result.unwrap_err().code,
                format!("key-not-taken:{}", start.id),
                "{library:?}"
            ),
        }
    }
}

// ---- An action taken away ----------------------------------------------------

fn steps_of(actions: &[&str]) -> Vec<Step> {
    let steps = actions.iter().map(|action| json!({ "do": action }));
    serde_json::from_value(serde_json::Value::Array(steps.collect())).unwrap()
}

fn added(from: Target, on: On, keys: &str, to: Target, actions: &[&str]) -> Edit {
    Edit::AddExit {
        from,
        on,
        keys: Some(keys.to_string()),
        ms: None,
        to,
        steps: steps_of(actions),
        like: None,
    }
}

/// The user (2026-12-27) took boxes away from the last one back and was turned
/// down, "because then nothing leads to rest any more". An action taken away
/// comes to the same: the recording it ended runs on, and the diagram warns.
#[test]
fn the_action_that_ends_a_recording_goes_though_no_way_leads_to_rest_then() {
    const ENDS: [&str; 4] = ["stop_recording", "recognize", "history", "insert"];
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let (mut made, checks) = made_on(platform, library);
            let (new, rest) = (Target::New, Target::Circle(REST));
            let tapped = Edit::Several {
                edits: vec![
                    added(rest, On::Press, "f9", new(1), &["start_recording"]),
                    added(new(1), On::Release, "f9", new(0), &[]),
                    added(new(0), On::Press, "f9", new(2), &ENDS),
                    added(new(2), On::Release, "f9", rest, &[]),
                ],
            };
            made.workflow = run(&made, &checks, tapped).unwrap().workflow;
            let on_f9 = |workflow: &Workflow, on: On, ends: bool| {
                exit_where(workflow, |exit| {
                    exit.keys.as_deref() == Some("f9")
                        && exit.on == on
                        && exit
                            .steps
                            .iter()
                            .any(|step| step.action == Action::StopRecording)
                            == ends
                })
                .clone()
            };
            let end = on_f9(&made.workflow, On::Press, true);
            let recording = Target::Circle(end.from);
            let led = |steps: &[&str], release: &[&str]| Edit::Several {
                edits: vec![
                    Edit::SetStepsOfEnd {
                        exit: end.id.clone(),
                        steps: steps_of(steps),
                    },
                    Edit::SetTarget {
                        exit: end.id.clone(),
                        to: new(1),
                    },
                    added(new(1), On::Release, "f9", recording, release),
                ],
            };
            let edited = run(&made, &checks, led(&[], &[])).unwrap();
            let now = exit_where(&edited.workflow, |exit| exit.id == end.id);
            assert!(now.steps.is_empty());
            let missing = Problem::NoWayToRest { circle: end.from };
            assert!(check(&edited.workflow, &checks).contains(&missing));

            // And so may what adds or does something new.
            let anew = led(&["discard_recording", "start_recording"], &[]);
            let refused = run(&made, &checks, anew).unwrap_err();
            assert!(refused.code.starts_with("unnamed:"), "{refused}");
            for edit in [
                Edit::Several {
                    edits: vec![
                        added(recording, On::Press, "f8", new(0), &[]),
                        added(new(0), On::Release, "f8", new(1), &[]),
                        added(new(1), On::Press, "f8", new(2), &[]),
                        added(new(2), On::Release, "f8", new(1), &[]),
                    ],
                },
            ] {
                let edited = run(&made, &checks, edit).unwrap();
                assert_eq!(edited.told, Told::Changed);
            }
        }
    }
}

/// F6 leads on in the recording to the one state where a key ends it: led back,
/// no way leads to rest any more, as after the box taken away.
#[test]
fn a_box_led_elsewhere_may_leave_no_way_to_rest() {
    const ENDS: [&str; 4] = ["stop_recording", "recognize", "history", "insert"];
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let (mut made, checks) = made_on(platform, library);
            let (new, rest) = (Target::New, Target::Circle(REST));
            let edits = vec![
                added(rest, On::Press, "f9", new(1), &["start_recording"]),
                added(new(1), On::Release, "f9", new(0), &[]),
                added(new(0), On::Press, "f6", new(2), &[]),
                added(new(2), On::Release, "f6", new(3), &[]),
                added(new(3), On::Press, "f9", new(4), &ENDS),
                added(new(4), On::Release, "f9", rest, &[]),
            ];
            made.workflow = run(&made, &checks, Edit::Several { edits })
                .unwrap()
                .workflow;
            let press = exit_where(&made.workflow, |exit| {
                exit.keys.as_deref() == Some("f6") && exit.on == On::Press
            })
            .clone();
            let up = exit_where(&made.workflow, |exit| {
                exit.from == press.to && exit.on == On::Release
            })
            .clone();
            let back = |edits: Vec<Edit>| {
                let led = Edit::SetTarget {
                    exit: up.id.clone(),
                    to: Target::Circle(press.from),
                };
                run(
                    &made,
                    &checks,
                    Edit::Several {
                        edits: [vec![led], edits].concat(),
                    },
                )
            };
            let edited = back(Vec::new()).unwrap();
            let missing = Problem::NoWayToRest { circle: press.from };
            assert!(check(&edited.workflow, &checks).contains(&missing));
            assert!(!edited.workflow.exits.iter().any(|exit| exit.from == up.to));
            // Only what the app can't carry out is refused beside it.
            let steps = steps_of(&["discard_recording", "start_recording"]);
            let refused = back(vec![Edit::SetSteps {
                exit: press.id.clone(),
                steps,
            }])
            .unwrap_err();
            assert!(refused.code.starts_with("unnamed:"), "{refused}");
        }
    }
}
