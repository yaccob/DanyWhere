//! The operations on a workflow: each one, its refusals with their
//! sentences' codes, undo, and random sequences of them that never leave a
//! workflow the checks refuse.

use serde_json::json;

use std::collections::{HashMap, HashSet};

use super::*;
use crate::append_text::KeyPlatform;
use crate::profiles::ProfileValues;
use crate::settings::{KeyboardImplementation, SystemFacts};
use crate::workflow::change::apply;
use crate::workflow::checks::check;
use crate::workflow::complete::{circles_of, COMPLETE};
use crate::workflow::happening::happening;
use crate::workflow::{
    errors, from_lists, Action, After, RuleOverride, Step, PRESSED_KEY, TOGGLE, TOGGLE_POST_PROCESS,
};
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

/// What is wrong with the boxes of `edited` themselves, by their ids.
fn faults_of(edited: &Edited, lists: &Made, checks: &CheckContext) -> HashMap<String, String> {
    let named = named(&edited.workflow, checks, |_| lists.clone());
    let faults = named.not_carried_out.into_values();
    let faults = faults.filter_map(|lacks| match lacks {
        Lacks::Fault { exit, code } => Some((exit, code)),
        _ => None,
    });
    faults.collect()
}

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
    // Two boxes of the picture; an entry that says that its state ignores a
    // key is none, and gives way to a box on that key.
    let is_box = |exit: &&Exit| exit.on == On::Press && exit.to != exit.from;
    let boxes: Vec<&Exit> = made.workflow.exits.iter().filter(is_box).collect();
    let beside = |one: &&Exit| {
        let mut others = boxes.iter();
        others.find(|other| other.from == one.from && other.id != one.id)
    };
    let (one, other) = boxes
        .iter()
        .find_map(|one| Some((*one, *beside(one)?)))
        .unwrap();
    let refused = run(
        &made,
        &checks,
        Edit::SetEvent {
            exit: one.id.clone(),
            on: On::Press,
            keys: other.keys.clone(),
        },
    )
    .unwrap_err();
    assert_eq!(refused.code, format!("key-in-state:{}", other.id));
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
    let before = made
        .workflow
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

// ---- A key let through ------------------------------------------------------

/// Which transitions of `workflow` let keys through: their id, the key they
/// are on and the keys let through.
fn let_through(workflow: &Workflow) -> Vec<String> {
    let mut found = Vec::new();
    for exit in &workflow.exits {
        let steps = exit.steps.iter();
        let passes = steps.filter(|step| step.action == Action::PassKey);
        let keys: Vec<&str> = passes.filter_map(|step| step.key.as_deref()).collect();
        if !keys.is_empty() {
            let on = exit.keys.as_deref().unwrap_or_default();
            found.push(format!("{} on {on}: {}", exit.id, keys.join(", ")));
        }
    }
    found
}

/// What lets which key through after each of `changes` to a workflow with F8
/// held back: letting go of it lets it through, F7 pressed over it both.
fn let_through_after(changes: &[Value]) -> Vec<Vec<String>> {
    let (made, checks) = on_macos();
    let f8 = json!({ "do": "pass_key", "key": "f8" });
    let exits = json!([
        { "id": "press", "from": 0, "on": "press", "keys": "f8", "to": 1,
          "steps": [{ "do": "start_secret" }] },
        { "id": "release", "from": 1, "on": "release", "keys": "f8", "to": 0,
          "steps": [{ "do": "discard_recording" }, f8] },
        { "id": "time", "from": 1, "on": "time", "keys": "f8", "to": 2,
          "steps": [{ "do": "reveal_recording" }] },
        { "id": "over", "from": 1, "on": "press", "keys": "f7", "to": 0,
          "steps": [{ "do": "discard_recording" }, f8, { "do": "pass_key", "key": "f7" }] },
    ]);
    let mut made = Made {
        workflow: Workflow {
            exits: serde_json::from_value(exits).unwrap(),
            ..made.workflow
        },
        ..made
    };
    let mut after = Vec::new();
    for change in changes {
        let edit = serde_json::from_value(change.clone()).unwrap();
        made.workflow = run(&made, &checks, edit).unwrap().workflow;
        after.push(let_through(&made.workflow));
    }
    after
}

fn new_key(exits: &[&str], keys: &str) -> Value {
    json!({ "op": "change_key", "exits": exits, "keys": keys })
}

#[test]
fn a_transition_on_another_key_lets_that_key_through() {
    let after = let_through_after(&[new_key(&["release"], "f9")]);
    assert_eq!(after, [["release on f9: f9", "over on f7: f8, f7"]]);
}

#[test]
fn a_key_held_down_beside_the_changed_one_is_let_through_as_before() {
    let after = let_through_after(&[new_key(&["over"], "f9")]);
    assert_eq!(after, [["release on f8: f8", "over on f9: f8, f9"]]);
}

/// Changed at every transition that waits for it, at once or one after the
/// other, or renamed: nothing waits for F8 any more, so none lets it through.
#[test]
fn a_key_changed_everywhere_is_let_through_nowhere() {
    let everywhere = ["release on f9: f9", "over on f7: f9, f7"];
    let all = ["press", "release", "time"];
    assert_eq!(let_through_after(&[new_key(&all, "f9")]), [everywhere]);
    let renamed = json!({ "op": "rename_key", "from": "f8", "to": "f9" });
    assert_eq!(let_through_after(&[renamed]), [everywhere]);
    let apart = [
        new_key(&["release"], "f9"),
        new_key(&["press", "time"], "f9"),
    ];
    let one_stays = ["release on f9: f9", "over on f7: f8, f7"];
    assert_eq!(let_through_after(&apart), [one_stays, everywhere]);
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
fn an_exits_steps_change_with_values_of_their_own_and_an_unknown_one_is_refused() {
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
    let runs = |edited: &Edited| {
        let (runs, _) =
            crate::workflow::stored::what_runs(named(&edited.workflow, &checks, |_| made.clone()));
        runs.workflow.exits.iter().any(|exit| exit.id == end.id)
    };
    let kept = run(
        &made,
        &checks,
        Edit::SetSteps {
            exit: end.id.clone(),
            steps: late,
        },
    );
    assert!(!runs(&kept.unwrap()));
    // Post-processing in a profile that never post-processes doesn't run.
    let mut never = checks.clone();
    never.never_post_processes = true;
    let mut with_post = end.steps.clone();
    with_post.insert(recognized + 1, post);
    let edited = run(
        &made,
        &never,
        Edit::SetSteps {
            exit: end.id.clone(),
            steps: with_post,
        },
    );
    let faults = faults_of(&edited.unwrap(), &made, &never);
    assert_eq!(faults[&end.id], "post-process-never");
    // The text inserted before the entry is kept: the end can't do that.
    let mut early = end.steps.clone();
    let insert = early
        .iter()
        .position(|step| step.action == Action::Insert)
        .expect("an end inserts");
    let step = early.remove(insert);
    early.insert(recognized + 1, step);
    let kept = run(
        &made,
        &checks,
        Edit::SetSteps {
            exit: end.id.clone(),
            steps: early,
        },
    );
    assert!(!runs(&kept.unwrap()));
    // Recognized before it stopped: such a box doesn't run, and is kept as drawn.
    let mut wrong = end.steps.clone();
    wrong.swap(0, 1);
    let kept = run(
        &made,
        &checks,
        Edit::SetSteps {
            exit: end.id.clone(),
            steps: wrong.clone(),
        },
    )
    .unwrap();
    let mut exits = kept.workflow.exits.iter();
    let of_it = exits.find(|exit| exit.id == end.id);
    assert_eq!(of_it.map(|exit| &exit.steps), Some(&wrong));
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
fn a_target_that_isnt_there_is_refused() {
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
    let named = named(&edited.workflow, &checks, |_| made.clone());
    assert_eq!(named.stopped(), HashSet::new());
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
        Some(&Origin::Ends(crate::end_keys::EndChoice::OfBox(
            "w1".to_string()
        )))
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
    let told = serde_json::to_value(Told::Changed).unwrap();
    assert_eq!(told, json!({ "kind": "changed" }));
}

#[test]
fn a_key_the_keyboard_library_doesnt_take_is_stored_and_its_box_doesnt_run() {
    // Tauri's shortcuts take no Fn, handy-keys does.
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
        let faults = faults_of(&result.unwrap(), &made, &checks);
        let fault = faults.get(&start.id).map(String::as_str);
        let expected = (!taken).then_some("key-not-taken");
        assert_eq!(fault, expected, "{library:?}");
    }
}

/// Which key it is and why, by the box itself; the others run on. What each
/// system can't send stands in the tests of `AppendKey::sent_as`.
#[test]
fn a_key_no_action_can_press_here_is_stored_and_its_box_says_which_and_why() {
    let (made, checks) = on_macos();
    let end = press_end(&made.workflow).clone();
    let not_sent = |keys: &str, why: &str| {
        let lacks = json!({ "kind": "key-not-sent", "exit": end.id, "keys": keys, "why": why });
        Some(lacks)
    };
    let as_it_stands = Some(json!({ "kind": "not-carried-out", "exit": end.id }));
    let cases = [
        ("Enter", "f5", None),
        ("shift", "f5", not_sent("shift", "modifiers_alone")),
        ("Hyper+Q", "f5", not_sent("Hyper+Q", "not_here")),
        // Its own: the same keys, named as the trigger has them.
        (PRESSED_KEY, "shift", not_sent("shift", "modifiers_alone")),
        // Whichever that one was.
        (PRESSED_KEY, "other", None),
        // No key.
        ("other", "f5", as_it_stands),
    ];
    for (key, own, lacks) in cases {
        let mut workflow = made.workflow.clone();
        let exits = workflow.exits.iter_mut();
        for exit in exits.filter(|exit| exit.id == end.id) {
            exit.keys = Some(own.to_string());
            exit.steps.retain(|step| step.action != Action::SendKey);
            exit.steps.push(Step::with_key(Action::SendKey, key));
        }
        let named = named(&workflow, &checks, |_| made.clone());
        assert_eq!(named.workflow, workflow, "{key}: stored as it is");
        let of_end = named.not_carried_out.get(&end.id);
        let of_end = of_end.map(|lacks| serde_json::to_value(lacks).unwrap());
        assert_eq!(of_end, lacks, "{key} at {own}");
        let others = named.not_carried_out.keys().filter(|id| **id != end.id);
        assert_eq!(others.count(), 0, "{key} at {own}");
    }
}

// ---- An action taken away ----------------------------------------------------

/// A transition stands for a start of its own wherever among its actions it
/// begins a recording, whatever becomes of the one before; not where it stops
/// that one, whose spoken instruction it then goes on to, and not where it begins
/// none.
#[test]
fn a_transition_that_begins_a_recording_is_a_start_of_its_own() {
    let (lists, _) = on_macos();
    let stands_for = |from: u32, steps: &str| {
        let steps: Vec<_> = steps.split(' ').map(|step| json!({ "do": step })).collect();
        let workflow: Workflow = serde_json::from_value(json!({
            "format": 1, "hold_ms": 300, "exits": [{
                "id": "drawn", "from": from, "on": "press", "keys": "f9", "to": 2,
                "steps": steps,
            }],
        }))
        .unwrap();
        origins_of(&workflow, &lists).remove("drawn")
    };
    let starts = |binding_id: String| Some(Origin::Starts { binding_id });
    for steps in [
        "start_recording",
        "start_secret",
        "discard_recording start_recording",
        "discard_recording start_secret",
        "discard_recording pass_key start_recording",
        "discard_recording pass_key start_secret",
        "send_key discard_recording start_recording",
    ] {
        let own = starts(decide::binding_in_state("drawn"));
        assert_eq!(stands_for(1, steps), own, "{steps}");
    }
    let own = starts(decide::binding_of_exit("drawn"));
    assert_eq!(stands_for(REST, "send_key start_recording"), own);
    for steps in [
        "discard_recording",
        "discard_recording pass_key",
        "reveal_recording",
        "append_typed",
        "stop_recording recognize start_instruction",
        "stop_recording recognize post_process start_instruction",
    ] {
        assert_eq!(stands_for(1, steps), None, "{steps}");
    }
}

// ---- What a deletion leaves --------------------------------------------------

/// The cases the page's stand-in for this program is held to as well
/// (`src/components/settings/workflow/removal.test.tsx`).
const REMOVALS: &str =
    include_str!("../../../../../../src/components/settings/workflow/testdata/removals.json");

#[derive(serde::Deserialize)]
struct Removal {
    name: String,
    /// Each as `from event key to`; its place is its id.
    ways: Vec<String>,
    /// The ways the person deletes.
    deleted: Vec<String>,
    left: Vec<String>,
}

fn way_of(exit: &Exit) -> String {
    let keys = exit.keys.as_deref().unwrap_or_default();
    format!("{} {} {keys} {}", exit.from, exit.on.name(), exit.to)
}

/// A workflow of `ways` with a name for each of its states, all of which are
/// marked as those that only wait, but for rest.
fn made_of(ways: &[String]) -> Workflow {
    let mut workflow = Workflow::new(300);
    for (nr, way) in ways.iter().enumerate() {
        let parts: Vec<&str> = way.split(' ').collect();
        let [from, on, keys, to] = parts[..] else {
            panic!("no way: {way}");
        };
        let exit = json!({
            "id": format!("x{nr}"),
            "from": from.parse::<u32>().unwrap(),
            "on": on,
            "keys": keys,
            "to": to.parse::<u32>().unwrap(),
        });
        workflow.exits.push(serde_json::from_value(exit).unwrap());
    }
    let mut circles = workflow.circle_numbers();
    circles.retain(|circle| *circle != REST);
    let named = circles.iter().map(|circle| (*circle, format!("S{circle}")));
    workflow.circle_names = named.collect();
    let mark = json!(circles);
    workflow.extra.insert(COMPLETE.to_string(), mark);
    workflow
}

fn after_edit(workflow: &Workflow, edit: Edit) -> Workflow {
    let (_, checks) = on_macos();
    let made = Made {
        workflow: workflow.clone(),
        origins: HashMap::new(),
        left_out: Vec::new(),
        not_carried_out: Default::default(),
    };
    run(&made, &checks, edit).unwrap().workflow
}

fn id_of(workflow: &Workflow, way: &str) -> String {
    exit_where(workflow, |exit| way_of(exit) == way).id.clone()
}

#[test]
fn a_deletion_leaves_what_one_gets_to_from_rest_with_its_names_and_marks() {
    let cases: Vec<Removal> = serde_json::from_str(REMOVALS).unwrap();
    assert!(cases.len() > 7);
    for case in cases {
        let workflow = made_of(&case.ways);
        let ids = case.deleted.iter().map(|way| id_of(&workflow, way));
        let mut edits: Vec<Edit> = ids.map(|exit| Edit::RemoveExit { exit }).collect();
        let edit = match edits.len() {
            1 => edits.remove(0),
            _ => Edit::Several { edits },
        };
        let now = after_edit(&workflow, edit);
        let left: Vec<String> = now.exits.iter().map(way_of).collect();
        assert_eq!(left, case.left, "{}", case.name);
        let circles: HashSet<u32> = now.circle_numbers().into_iter().collect();
        let named = now.circle_names.keys().copied();
        let mark = circles_of(&now.extra[COMPLETE]).unwrap();
        for circle in named.chain(mark) {
            assert!(circles.contains(&circle), "{}: {circle}", case.name);
        }
        let mut names = circles;
        names.remove(&REST);
        assert_eq!(now.circle_names.len(), names.len(), "{}", case.name);
    }
}

/// Nobody drew at a state that loses a release that way: it only waits still, and
/// an end that leads there is one to rest for the lists too.
#[test]
fn a_state_that_only_waits_is_marked_so_without_a_release_that_went() {
    let ways = [
        "0 press f8 1",
        "0 command toggle 1",
        "1 press f6 2",
        "2 release f8 2",
        "2 release f6 0",
    ];
    let workflow = made_of(&ways.map(str::to_string));
    let exit = id_of(&workflow, ways[0]);
    let now = after_edit(&workflow, Edit::RemoveExit { exit });
    let left: Vec<String> = now.exits.iter().map(way_of).collect();
    assert_eq!(left, [ways[1], ways[2], ways[4]]);
    assert_eq!(circles_of(&now.extra[COMPLETE]), Some(vec![1, 2]));
}

/// With more keys down in more orders than can be looked through, nobody knows
/// which release comes: each one stays.
#[test]
#[ignore = "long: run on purpose, with --ignored"]
fn a_deletion_leaves_every_release_where_there_are_too_many_ways_to_look_through() {
    let mut ways = vec!["0 press f20 1".to_string(), "0 press f21 1".to_string()];
    ways.extend(["1 release f20 0", "1 release f21 0"].map(str::to_string));
    for key in 1..=10 {
        for (at, to) in [(1, 2), (2, 1)] {
            ways.push(format!("{at} press f{key} {to}"));
            ways.push(format!("{at} time f{key} {at}"));
        }
    }
    let workflow = made_of(&ways);
    let exit = id_of(&workflow, &ways[0]);
    let now = after_edit(&workflow, Edit::RemoveExit { exit });
    let left: Vec<String> = now.exits.iter().map(way_of).collect();
    assert_eq!(left, ways[1..]);
    assert_eq!(happening(&now), None, "so many ways");
}

/// Only a deletion does: what leads elsewhere, moves on another key or is there
/// anew takes nothing away, neither what is loose already nor what gets so.
#[test]
fn no_other_change_takes_away_what_is_loose() {
    let ways = [
        "0 press f5 1",
        "1 press f6 2",
        "2 press f7 0",
        "7 press f8 8",
    ];
    let workflow = made_of(&ways.map(str::to_string));
    let first = || id_of(&workflow, ways[0]);
    let add = || Edit::AddExit {
        from: Target::Circle(REST),
        on: On::Press,
        keys: Some("f9".to_string()),
        ms: None,
        to: Target::Circle(REST),
        steps: Vec::new(),
        like: None,
    };
    let changes = [
        Edit::SetTarget {
            exit: first(),
            to: Target::Circle(REST),
        },
        Edit::SetEvent {
            exit: first(),
            on: On::Release,
            keys: Some("f5".to_string()),
        },
        Edit::ChangeKey {
            exits: vec![first()],
            keys: "f10".to_string(),
        },
        Edit::SetHoldMs { ms: 400 },
        add(),
        // The form of a new box takes the one it stood in for along.
        Edit::Several {
            edits: vec![Edit::RemoveExit { exit: first() }, add()],
        },
        Edit::Several { edits: Vec::new() },
    ];
    for change in changes {
        let now = after_edit(&workflow, change.clone());
        for way in &ways[1..] {
            let there = now.exits.iter().any(|exit| way_of(exit) == *way);
            assert!(there, "{way} is gone by {change:?}");
        }
        assert_eq!(now.circle_names, workflow.circle_names, "{change:?}");
    }
    let read = Workflow::from_json(&workflow.to_json()).unwrap();
    assert_eq!(read, workflow);
}
