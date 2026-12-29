//! What a change is turned down for because it can't be, on the factory's
//! workflow with every release a box of its own, and on an older one that
//! breaks some of it already.

use super::super::complete::testing::switched_off;
use super::super::edit::{apply, EditContext, Refused, Target};
use super::super::tests::{ending, exit, on_macos};
use super::super::{from_lists, Action, Exit, Step, REST};
use super::*;

/// The factory's workflow on macOS, complete.
fn factory() -> Workflow {
    let stored = serde_json::from_str(include_str!("../factory-macos.json")).unwrap();
    Workflow::from_json(&stored).unwrap()
}

fn made(workflow: &Workflow, edit: &Edit) -> Result<Workflow, Refused> {
    let checks = on_macos();
    let values = crate::settings::loaded_for(
        &crate::settings::SystemFacts {
            platform: Some(checks.platform),
            ..Default::default()
        },
        serde_json::json!({}),
    );
    let values = values.default_values.unwrap();
    let lists = &from_lists(&values, 300, checks.platform, checks.library);
    let edited = apply(workflow, edit, &EditContext { checks, lists })?;
    Ok(edited.workflow)
}

/// What `edit` of `workflow` is refused with; empty where it isn't for what
/// can't be.
fn refused(workflow: &Workflow, edit: Edit) -> String {
    let refused = made(workflow, &edit).err();
    let code = refused.map(|refused| refused.code).unwrap_or_default();
    let ours = [STILL_DOWN, ALREADY_HELD, REST_WITH_KEY];
    if ours.iter().any(|one| code.starts_with(one)) {
        code
    } else {
        String::new()
    }
}

/// [`refused`] where the coordinator decides, the way back: there no state
/// waits for a release before rest.
fn refused_on_the_way_back(workflow: &Workflow, edit: Edit) -> String {
    switched_off(|| refused(workflow, edit))
}

/// Makes `edit`, which leads a box to rest with `key` down, and has it wait for
/// the release of that key first, in a state of its own: no key is down at rest,
/// and every other box stays word for word.
fn waits_before_rest(workflow: &Workflow, edit: Edit, key: &str) {
    let now = made(workflow, &edit).unwrap();
    let bare = |exit: &Exit| Exit {
        extra: Default::default(),
        ..exit.clone()
    };
    let had: Vec<Exit> = workflow.exits.iter().map(bare).collect();
    let (stay, other): (Vec<Exit>, Vec<Exit>) = now
        .exits
        .iter()
        .map(bare)
        .partition(|exit| had.contains(exit));
    let [box_, release] = &other[..] else {
        panic!("a box and its release: {other:?}");
    };
    assert_eq!((release.from, release.to), (box_.to, REST));
    assert_eq!(
        (&release.on, release.keys.as_deref()),
        (&On::Release, Some(key))
    );
    assert_eq!(release.steps, []);
    let others = had.into_iter().filter(|exit| exit.id != box_.id);
    assert_eq!(stay, others.collect::<Vec<_>>());
    assert_eq!(impossible(&now), []);
}

fn add(from: u32, on: On, keys: &str, to: u32, steps: Vec<Step>) -> Edit {
    Edit::AddExit {
        from: Target::Circle(from),
        on,
        keys: Some(keys.to_string()),
        ms: None,
        to: Target::Circle(to),
        steps,
        like: None,
    }
}

/// A press, a release into a state of its own, and the way back.
fn tap(from: u32, keys: &str) -> Edit {
    let new = Target::New(1);
    let mut press = add(from, On::Press, keys, REST, vec![]);
    let mut release = add(REST, On::Release, keys, REST, vec![]);
    if let Edit::AddExit { to, .. } = &mut press {
        *to = new;
    }
    if let Edit::AddExit { from, .. } = &mut release {
        *from = new;
    }
    Edit::Several {
        edits: vec![press, release],
    }
}

#[test]
fn nothing_in_the_factory_s_workflow_can_t_be() {
    assert_eq!(impossible(&factory()), []);
}

#[test]
fn a_key_that_is_down_is_not_pressed_once_more() {
    // 1 is come to with Space down, 13 as well, with nothing recorded.
    for from in [1, 13] {
        let again = add(from, On::Press, "alt+space", 12, vec![]);
        assert_eq!(refused(&factory(), again), "key-still-down:alt+space");
    }
    assert_eq!(refused(&factory(), tap(REST, "f9")), "");
}

/// The same by changing a box: its key, its event or where it leads.
#[test]
fn a_box_is_not_changed_into_one_that_can_t_be() {
    let press = |keys: &str| Edit::SetEvent {
        exit: "x10".to_string(),
        on: On::Press,
        keys: Some(keys.to_string()),
    };
    assert_eq!(refused(&factory(), press("space")), "key-still-down:space");
    assert_eq!(refused(&factory(), press("f9")), "");
    let to_rest = |exit: &str| Edit::SetTarget {
        exit: exit.to_string(),
        to: Target::Circle(REST),
    };
    assert_eq!(
        refused_on_the_way_back(&factory(), to_rest("x6")),
        "rest-with-key-down:ctrl+space"
    );
    waits_before_rest(&factory(), to_rest("x6"), "ctrl+space");
}

#[test]
fn a_key_that_was_held_is_not_held_once_more() {
    // 2 is come to once Space was held.
    let again = add(2, On::Time, "ctrl+space", 5, vec![]);
    assert_eq!(refused(&factory(), again), "key-already-held:ctrl+space");
}

#[test]
fn rest_is_not_come_to_with_a_key_down() {
    let mut without_x8 = factory();
    without_x8.exits.retain(|exit| exit.id != "x8");
    for (workflow, end, key) in [
        (factory(), add(3, On::Press, "f9", REST, ending()), "f9"),
        (
            without_x8,
            add(1, On::Command, "toggle", REST, ending()),
            "ctrl+space",
        ),
    ] {
        let refused = refused_on_the_way_back(&workflow, end.clone());
        assert_eq!(refused, format!("rest-with-key-down:{key}"));
        waits_before_rest(&workflow, end, key);
    }
}

/// The factory's workflow with a state F9 switches to, and `more` out of it;
/// 41 waits for F9's release.
fn switch(more: Vec<Exit>) -> Workflow {
    let mut workflow = factory();
    workflow.exits.extend([
        exit("there", REST, On::Press, Some("f9"), 40, vec![]),
        exit("up", 41, On::Release, Some("f9"), REST, vec![]),
    ]);
    workflow.exits.extend(more);
    workflow
}

fn other_key(exit: &str) -> Edit {
    Edit::ChangeKey {
        exits: vec![exit.to_string()],
        keys: "f8".to_string(),
    }
}

/// A key whose release nothing waits for may have gone up, as completing has
/// it: there and back by one key, each of the two boxes gets another, and only
/// it and the release that is its own.
#[test]
fn a_key_nothing_waits_for_is_not_down_at_rest() {
    let back = exit("back", 40, On::Press, Some("f9"), 41, vec![]);
    let workflow = switch(vec![back]);
    for (changed, its) in [("there", vec!["there"]), ("back", vec!["up", "back"])] {
        let now = made(&workflow, &other_key(changed)).unwrap();
        let is = |workflow: &Workflow| -> Vec<Exit> {
            let exits = workflow.exits.iter().cloned();
            exits
                .map(|exit| Exit {
                    extra: Default::default(),
                    ..exit
                })
                .collect()
        };
        let mut wanted = is(&workflow);
        for exit in wanted.iter_mut().filter(|e| its.contains(&e.id.as_str())) {
            exit.keys = Some("f8".to_string());
        }
        assert_eq!(is(&now), wanted, "{changed}");
    }
}

/// Another state led back from by the same key shares the state that waits for
/// its release: one of the two boxes on another key, that one is let go of
/// there beside it, and which of them is down hangs on the way.
#[test]
fn a_key_down_on_some_ways_alone_is_not_down_at_rest() {
    let workflow = switch(vec![
        exit("back", 40, On::Press, Some("f9"), 41, vec![]),
        exit("other", REST, On::Press, Some("f7"), 43, vec![]),
        exit("other back", 43, On::Press, Some("f9"), 41, vec![]),
    ]);
    let on = |workflow: &Workflow, key: &str| -> Vec<(u32, On)> {
        let exits = workflow.exits.iter();
        let its = exits.filter(|exit| exit.keys.as_deref() == Some(key));
        its.map(|exit| (exit.from, exit.on.clone())).collect()
    };
    let had = on(&workflow, "f9");
    let (press, release) = (On::Press, (41, On::Release));
    for (changed, wanted, stay) in [
        ("there", vec![(REST, press.clone())], had.len() - 1),
        ("other", vec![(REST, press.clone())], had.len()),
        (
            "back",
            vec![(40, press.clone()), release.clone()],
            had.len() - 1,
        ),
        ("other back", vec![(43, press), release], had.len() - 1),
    ] {
        let now = made(&workflow, &other_key(changed)).unwrap();
        assert_eq!(on(&now, "f8"), wanted, "{changed}");
        assert_eq!(on(&now, "f9").len(), stay, "{changed}");
    }
}

/// One whose release a box waits for is down until then: a press that could
/// never come before would lead to rest with both.
#[test]
fn a_key_a_box_waits_for_is_down_at_rest() {
    let workflow = switch(vec![
        exit("let go", 40, On::Release, Some("f9"), 42, vec![]),
        exit("back", 42, On::Press, Some("f9"), 41, vec![]),
        exit("never", 40, On::Press, Some("f9"), REST, vec![]),
    ]);
    let refused = refused(&workflow, other_key("there"));
    assert_eq!(refused, "rest-with-key-down:f8");
}

/// An older file ends with a key down; it may get another such end, but no
/// press that can't be.
#[test]
fn what_an_older_file_has_keeps_nobody_from_changing_it() {
    let record = vec![Step::of(Action::StartRecording)];
    let older = Workflow {
        exits: vec![
            exit("start", 0, On::Press, Some("space"), 1, record),
            exit("up", 1, On::Release, Some("space"), 2, vec![]),
            exit("end", 2, On::Press, Some("space"), 0, ending()),
        ],
        ..Workflow::new(300)
    };
    let codes: Vec<&str> = impossible(&older).iter().map(|one| one.code).collect();
    assert_eq!(codes, [REST_WITH_KEY]);
    assert_eq!(refused(&older, add(2, On::Press, "f9", 0, ending())), "");
    let again = add(1, On::Press, "space", 2, vec![]);
    assert_eq!(refused(&older, again), "key-still-down:space");
}

/// An undo brings back what was there, whatever it says.
#[test]
fn an_undo_is_never_turned_down_for_it() {
    let mut broken = factory();
    let again: Exit = exit("again", 1, On::Press, Some("space"), 12, vec![]);
    broken.exits.push(again);
    let undo = Edit::Replace {
        workflow: broken.to_json(),
        entries: Vec::new(),
        follows: false,
        noted: Default::default(),
    };
    assert_eq!(refused(&factory(), undo), "");
}

/// Taking a box away never makes another one impossible, and never brings a
/// key to rest: for every box of the factory's workflow and every two.
#[test]
fn no_box_taken_away_is_turned_down_for_it() {
    let workflow = factory();
    let without = |workflow: &Workflow, at: usize| {
        let mut less = workflow.clone();
        less.exits.remove(at);
        less
    };
    for first in 0..workflow.exits.len() {
        let one = without(&workflow, first);
        assert_eq!(impossible(&one), [], "{}", workflow.exits[first].id);
        for second in first..one.exits.len() {
            assert_eq!(impossible(&without(&one, second)), [], "{first}, {second}");
        }
    }
}
