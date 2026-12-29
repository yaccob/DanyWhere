//! A change made to a complete workflow, for every change the page offers: the
//! changed box alone gets or loses a circle that waits, every other stays as it
//! is.

use std::collections::{BTreeMap, BTreeSet};

mod already_up;

use super::names_exits;
use crate::append_text::KeyPlatform::{self, Linux, Macos, Windows};
use crate::settings::KeyboardImplementation;
use crate::workflow::complete::testing::{switched_off, switched_on};
use crate::workflow::complete::tests::{example, factory, older};
use crate::workflow::complete::{complete, complete as complete_anew, made, whole};
use crate::workflow::edit::{apply, Edit, EditContext, Edited, Refused, Target, Told};
use crate::workflow::keys::same_key;
use crate::workflow::model::{Action, Exit, On, Step, Workflow, OTHER_KEY, REST};
use crate::workflow::tests::random_lists::Numbers;
use crate::workflow::{CheckContext, Made};

/// A key no workflow here names.
const FREE: &str = "f17";

fn made_of(workflow: &Workflow) -> Made {
    Made {
        workflow: workflow.clone(),
        left_out: Vec::new(),
        origins: Default::default(),
    }
}

fn context(platform: KeyPlatform) -> CheckContext {
    CheckContext::new(platform, KeyboardImplementation::HandyKeys)
}

fn made_to(workflow: &Workflow, edit: &Edit, platform: KeyPlatform) -> Result<Edited, Refused> {
    let checks = context(platform);
    let lists = &made_of(workflow);
    apply(workflow, edit, &EditContext { checks, lists })
}

/// `workflow` as text, its circles numbered as the exits come to them and
/// without ids: what is the same then does the same with every row of keys.
fn shape(workflow: &Workflow) -> Vec<String> {
    let mut exits: Vec<_> = workflow.exits.iter().collect();
    let waits = made(workflow);
    // Those that wait last, each circle's by its keys.
    let of = |circle: u32| -> String {
        if !waits.contains(&circle) {
            return circle.to_string();
        }
        let mut keys: Vec<&str> = workflow
            .exits_from(circle)
            .filter_map(|exit| exit.keys.as_deref())
            .collect();
        keys.sort_unstable();
        format!("waits for {keys:?}")
    };
    exits.sort_by_key(|exit| exit.from);
    let mut lines: Vec<String> = exits
        .into_iter()
        .map(|exit| {
            let (from, to) = (of(exit.from), of(exit.to));
            let steps = serde_json::to_string(&exit.steps).unwrap();
            let pieces = &exit.pieces;
            let (on, keys, ms) = (&exit.on, &exit.keys, exit.ms);
            format!("{from} {on:?} {keys:?} {ms:?} -> {to}: {steps} {pieces:?}")
        })
        .collect();
    lines.sort();
    lines.push(format!("{:?} {}", workflow.circle_names, workflow.hold_ms));
    lines
}

fn adds(from: Target, on: On, keys: &str, to: Target, steps: Vec<Step>) -> Edit {
    Edit::AddExit {
        from,
        on,
        keys: Some(keys.to_string()),
        ms: None,
        to,
        steps,
        like: None,
    }
}

/// The changes the page offers for `workflow`, at every box, state and key.
fn offered(workflow: &Workflow) -> Vec<Edit> {
    let mut edits = Vec::new();
    let circles = workflow.circle_numbers();
    let mut keys: Vec<String> = Vec::new();
    for exit in &workflow.exits {
        let id = || exit.id.clone();
        edits.push(Edit::RemoveExit { exit: id() });
        edits.extend(circles.iter().map(|to| Edit::SetTarget {
            exit: id(),
            to: Target::Circle(*to),
        }));
        for on in [On::Press, On::Release, On::Time] {
            edits.push(Edit::SetEvent {
                exit: id(),
                on,
                keys: exit.keys.clone(),
            });
        }
        edits.push(Edit::SetEvent {
            exit: id(),
            on: exit.on.clone(),
            keys: Some(FREE.to_string()),
        });
        edits.push(Edit::SetStepsOfEnd {
            exit: id(),
            steps: exit
                .steps
                .iter()
                .map(|step| match step.action {
                    Action::Insert => Step::of(Action::Clipboard),
                    _ => step.clone(),
                })
                .collect(),
        });
        edits.push(Edit::SetPiecesOfEnd {
            exit: id(),
            pieces: Some(Default::default()),
        });
        let key = exit.keys.clone().filter(|key| key != OTHER_KEY);
        if let Some(key) = key.filter(|key| exit.on != On::Command && !keys.contains(key)) {
            keys.push(key);
        }
    }
    for key in &keys {
        let to = [FREE, "ctrl+alt+f17"].into_iter();
        edits.extend(to.chain(keys.iter().map(String::as_str)).map(|to| {
            let from = key.clone();
            let to = to.to_string();
            Edit::RenameKey { from, to }
        }));
    }
    let keys = keys.iter().map(String::as_str).chain([FREE]);
    let keys: Vec<&str> = keys.collect();
    for &circle in &circles {
        let from = Target::Circle(circle);
        for key in &keys {
            for on in [On::Press, On::Release, On::Time] {
                edits.push(adds(from, on, key, Target::Circle(REST), Vec::new()));
            }
            // A key tapped, and one that leads on to a state with a way back.
            edits.push(Edit::Several {
                edits: vec![
                    adds(from, On::Press, key, Target::New(1), Vec::new()),
                    adds(
                        Target::New(1),
                        On::Release,
                        key,
                        Target::Circle(REST),
                        Vec::new(),
                    ),
                ],
            });
            edits.push(Edit::Several {
                edits: vec![
                    adds(from, On::Press, key, Target::New(0), Vec::new()),
                    adds(
                        Target::New(0),
                        On::Press,
                        "f18",
                        Target::Circle(REST),
                        Vec::new(),
                    ),
                ],
            });
        }
        edits.push(Edit::SetCircleName {
            circle: from,
            name: Some("Mail".to_string()),
        });
    }
    edits.push(Edit::SetHoldMs { ms: 450 });
    edits
}

fn every_workflow() -> Vec<(String, Workflow, KeyPlatform)> {
    let all = older().into_iter().map(|(name, workflow)| {
        let platform = match &name {
            name if name.contains("platform: Windows") => Windows,
            name if name.contains("platform: Linux") => Linux,
            _ => Macos,
        };
        (name, workflow, platform)
    });
    all.collect()
}

/// What the older run plays: the same as before the workflow was completed.
#[test]
fn the_older_form_of_a_complete_workflow_is_the_one_it_was_made_of() {
    for (name, old, _) in every_workflow() {
        let complete = complete(&old);
        let back = super::older(&complete);
        assert_eq!(made(&back), Vec::<u32>::new(), "{name}");
        assert_eq!(shape(&complete_anew(&back)), shape(&complete), "{name}");
        // A release at rest that did nothing is all that may be missing, and
        // one that did something has moved to the end.
        let (was, is) = (shape(&old), shape(&back));
        let missing: Vec<_> = was.iter().filter(|exit| !is.contains(exit)).collect();
        let nothing = |exit: &&String| exit.starts_with("0 Release") && exit.contains("-> 0: []");
        assert!(missing.iter().all(nothing), "{name}: {missing:?}");
        assert!(is.iter().all(|exit| was.contains(exit)), "{name}");
    }
}

/// The factory's workflow on macOS, complete, and what `edit` makes of it.
fn on_factory(edit: &Edit) -> (Workflow, Edited) {
    switched_on(|| {
        let whole = whole(&factory(Macos));
        let edited = made_to(&whole, edit, Macos).unwrap();
        (whole, edited)
    })
}

/// The exit on `on` of `keys` out of `from`.
fn found(workflow: &Workflow, from: u32, on: On, keys: &str) -> Exit {
    let mut exits = workflow.exits_from(from);
    let found = exits.find(|exit| exit.on == on && exit.keys.as_deref() == Some(keys));
    found.unwrap().clone()
}

/// A circle that waits for ⌃Space alone, with the exit out of it.
fn waits_for_start(workflow: &Workflow) -> (u32, Exit) {
    let alone = |circle: &u32| {
        let mut out = workflow.exits_from(*circle);
        let first = out.next().and_then(|exit| exit.keys.as_deref());
        out.next().is_none() && first == Some("ctrl+space")
    };
    let circle = made(workflow).into_iter().find(alone).unwrap();
    let release = workflow.exits_from(circle).next().unwrap().clone();
    (circle, release)
}

#[test]
fn a_new_key_keeps_the_state_that_waits_for_it_with_its_number_and_box() {
    let old = switched_on(|| whole(&factory(Macos)));
    let (circle, release) = waits_for_start(&old);
    let from = release.keys.clone().unwrap();
    let (old, edited) = on_factory(&Edit::RenameKey {
        from,
        to: FREE.to_string(),
    });
    assert_eq!(edited.told, Told::Changed);
    let is = found(&edited.workflow, circle, On::Release, FREE);
    assert_eq!((is.id, is.to), (release.id, release.to));
    assert_eq!(made(&edited.workflow), made(&old));
    let ids = |workflow: &Workflow| -> Vec<String> {
        workflow.exits.iter().map(|exit| exit.id.clone()).collect()
    };
    assert_eq!(ids(&edited.workflow), ids(&old));
}

#[test]
fn the_last_end_by_a_key_takes_the_state_that_waits_for_it_along() {
    let old = switched_on(|| whole(&example()));
    // ⌃F9 is down as the named state is left for rest, and nowhere else.
    let end = old.exits.iter().find(|exit| exit.id == "u2").unwrap();
    let waits = end.to;
    let remove = Edit::RemoveExit {
        exit: "u2".to_string(),
    };
    let edited = switched_on(|| made_to(&old, &remove, Macos)).unwrap();
    // Part of the box, it isn't told apart.
    assert_eq!(edited.told, Told::Changed);
    assert!(!edited.workflow.circle_numbers().contains(&waits));
    assert!(!made(&edited.workflow).contains(&waits));
}

#[test]
fn a_new_state_gets_no_number_a_state_that_waits_has() {
    let (old, edited) = on_factory(&Edit::Several {
        edits: vec![
            adds(
                Target::Circle(REST),
                On::Press,
                FREE,
                Target::New(0),
                Vec::new(),
            ),
            adds(
                Target::New(0),
                On::Release,
                FREE,
                Target::Circle(REST),
                Vec::new(),
            ),
        ],
    });
    let new = found(&edited.workflow, REST, On::Press, FREE).to;
    assert_eq!(new, old.circle_numbers().into_iter().max().unwrap() + 1);
    assert_eq!(made(&edited.workflow), made(&old));
}

#[test]
fn a_state_that_waits_and_is_drawn_at_is_a_state_like_any_other() {
    let old = switched_on(|| whole(&factory(Macos)));
    let (circle, release) = waits_for_start(&old);
    let id = || release.id.clone();
    let changes = [
        Edit::SetSteps {
            exit: id(),
            steps: vec![Step::of(Action::StartRecording)],
        },
        Edit::SetCircleName {
            circle: Target::Circle(circle),
            name: Some("Mail".to_string()),
        },
        Edit::Several {
            edits: vec![
                adds(
                    Target::Circle(circle),
                    On::Press,
                    FREE,
                    Target::New(0),
                    Vec::new(),
                ),
                adds(
                    Target::New(0),
                    On::Press,
                    "f18",
                    Target::Circle(REST),
                    Vec::new(),
                ),
            ],
        },
        Edit::RemoveExit { exit: id() },
    ];
    for edit in changes {
        // Steps that start need a state that records.
        let edit = match edit {
            Edit::SetSteps { .. } => Edit::Several {
                edits: vec![
                    edit,
                    Edit::SetTarget {
                        exit: id(),
                        to: Target::Circle(
                            old.exits
                                .iter()
                                .find(|exit| {
                                    exit.from == REST
                                        && exit.steps == [Step::of(Action::StartRecording)]
                                })
                                .unwrap()
                                .to,
                        ),
                    },
                ],
            },
            edit => edit,
        };
        let made_it = switched_on(|| made_to(&old, &edit, Macos));
        let edited = made_it.unwrap_or_else(|refused| panic!("{edit:?}: {refused}"));
        let now = edited.workflow;
        assert!(!made(&now).contains(&circle), "{edit:?}");
        assert!(now.circle_numbers().contains(&circle), "{edit:?}");
        // What was drawn stays with the next read and the next change.
        assert_eq!(switched_on(|| whole(&now)), now);
        let out: Vec<Exit> = now.exits_from(circle).cloned().collect();
        let next = switched_on(|| made_to(&now, &Edit::SetHoldMs { ms: 450 }, Macos));
        let next = next.unwrap().workflow;
        assert_eq!(next.exits_from(circle).cloned().collect::<Vec<_>>(), out);
        assert_eq!(next.exits.len(), now.exits.len(), "{edit:?}");
    }
}

/// Once a start waits for its key to go up, the states that wait do the same
/// as theirs does, each by its own name for the key: ⌃Space and ⌃⇧Space are
/// one key for a release. Rest has that way once, after the next change too.
#[test]
fn a_start_as_its_key_goes_up_stays_the_only_one_through_the_next_change() {
    let (mut seen, mut twice) = (Vec::new(), Vec::new());
    let mut made: BTreeMap<String, usize> = BTreeMap::new();
    for (name, old, platform) in every_workflow() {
        let shape = shape(&old);
        if seen.contains(&shape) {
            continue;
        }
        seen.push(shape);
        let old = switched_on(|| whole(&old));
        for start in old.exits_from(REST).filter(|exit| exit.on == On::Press) {
            let up = Edit::SetEvent {
                exit: start.id.clone(),
                on: On::Release,
                keys: start.keys.clone(),
            };
            let Ok(first) = switched_on(|| made_to(&old, &up, platform)) else {
                continue;
            };
            let hold = Edit::SetHoldMs { ms: 450 };
            let second = switched_on(|| made_to(&first.workflow, &hold, platform)).unwrap();
            let at_rest =
                |workflow: &Workflow| -> Vec<Exit> { workflow.exits_from(REST).cloned().collect() };
            let (was, is) = (at_rest(&first.workflow), at_rest(&second.workflow));
            if is != was {
                let more: Vec<_> = is.iter().filter(|exit| !was.contains(exit)).collect();
                let more: Vec<_> = more.iter().map(|exit| (&exit.on, &exit.keys)).collect();
                twice.push(format!("{name}, {:?}: {more:?}", start.keys));
            }
            *made.entry(format!("{platform:?}")).or_default() += 1;
        }
    }
    assert_eq!(made.len(), 3, "{made:?}");
    assert!(
        twice.is_empty(),
        "{} of {made:?} got more: {twice:#?}",
        twice.len()
    );
}

/// Each box of a complete workflow goes, the releases of the states that wait
/// too.
#[test]
fn every_box_of_a_complete_workflow_can_be_taken_away() {
    for platform in [Macos, Windows, Linux] {
        let old = switched_on(|| whole(&factory(platform)));
        for exit in &old.exits {
            let edit = Edit::RemoveExit {
                exit: exit.id.clone(),
            };
            let now = switched_on(|| made_to(&old, &edit, platform))
                .unwrap_or_else(|refused| panic!("{exit:?}: {refused}"))
                .workflow;
            assert!(now.exits.iter().all(|other| other.id != exit.id));
        }
    }
}

/// What the picture shows between an end and rest is chosen as a target, too:
/// a command that led there would wait for a key that never goes up.
#[test]
fn what_is_led_to_a_state_that_waits_leads_to_rest() {
    let old = switched_on(|| whole(&factory(Macos)));
    let (circle, _) = waits_for_start(&old);
    let command = |exit: &&Exit| exit.on == On::Command && exit.to == REST;
    let press = |exit: &&Exit| exit.on == On::Press && exit.to == circle;
    let command = old.exits.iter().find(command).unwrap();
    let press = old.exits.iter().find(press).unwrap();
    // One that leaves a key down takes that key's own way.
    for exit in [command, press] {
        for to in made(&old).into_iter().chain([REST]) {
            let lead = Edit::SetTarget {
                exit: exit.id.clone(),
                to: Target::Circle(to),
            };
            let edited = switched_on(|| made_to(&old, &lead, Macos)).unwrap();
            assert_eq!(edited.told, Told::Unchanged, "{exit:?} to {to}");
        }
    }
}

#[test]
fn a_change_that_changes_nothing_leaves_the_workflow_as_it_is() {
    let old = switched_on(|| whole(&factory(Macos)));
    let hold = Edit::SetHoldMs { ms: old.hold_ms };
    let edited = switched_on(|| made_to(&old, &hold, Macos)).unwrap();
    assert_eq!(edited.told, Told::Unchanged);
    let without_note = crate::workflow::edit::bare(&edited.workflow);
    assert_eq!(without_note, old);
}

/// A release goes by the main key: where rest begins a recording as ⌃⌥⇧Space
/// goes up, the state that waits for ⌃⌥Space does it for that one too, and the
/// older form has that box once, as it was drawn.
#[test]
fn what_rest_does_as_a_key_goes_up_comes_back_once() {
    let releases = |workflow: &Workflow, keys: &str| {
        let at_rest = workflow.exits_from(REST).filter(|exit| {
            let own = exit.keys.as_deref();
            exit.on == On::Release && own.is_some_and(|own| same_key(own, keys))
        });
        at_rest.count()
    };
    let mut played = 0;
    for (name, old, _) in every_workflow() {
        let presses = |exit: &&Exit| exit.from == REST && exit.on == On::Press;
        for start in old.exits.iter().filter(presses) {
            let keys = start.keys.as_deref().unwrap();
            let shares = |other: &Exit| {
                let own = other.keys.as_deref().unwrap_or_default();
                other.id != start.id && own != keys && same_key(own, keys)
            };
            if !old.exits.iter().filter(presses).any(shares) {
                continue;
            }
            let mut changed = old.clone();
            let at = changed.exits.iter_mut().find(|exit| exit.id == start.id);
            at.unwrap().on = On::Release;
            let was = releases(&changed, keys);
            let back = super::older(&complete(&changed));
            assert_eq!(releases(&back, keys), was, "{name}, {}", start.id);
            played += 1;
        }
    }
    assert!(played > 0);
}

/// A press at rest, and in the state it leads to the release of the key that
/// starts and ends: it comes only where that key is still down at rest, and in
/// a complete workflow it never is.
fn only_with_the_end_s_key_down() -> Edit {
    let (rest, new) = (Target::Circle(REST), Target::New(0));
    let edits = vec![
        adds(rest, On::Press, FREE, new, Vec::new()),
        adds(new, On::Release, "ctrl+space", rest, Vec::new()),
        adds(new, On::Press, "f18", rest, Vec::new()),
    ];
    Edit::Several { edits }
}

/// The exits of `was` that aren't in `now` or lead elsewhere there, and those
/// that came; but for `changed` and what only those lead to.
fn others_changed(was: &Workflow, now: &Workflow, changed: &[&str]) -> Vec<String> {
    let of_others = |workflow: &Workflow| -> BTreeMap<String, u32> {
        let mut others = workflow.clone();
        others
            .exits
            .retain(|exit| !changed.contains(&exit.id.as_str()));
        crate::workflow::edit::prune(&mut others);
        let exits = others.exits.into_iter();
        exits.map(|exit| (exit.id, exit.to)).collect()
    };
    let all = |workflow: &Workflow| -> BTreeMap<String, u32> {
        let exits = workflow.exits.iter();
        exits.map(|exit| (exit.id.clone(), exit.to)).collect()
    };
    let (had, has) = (all(was), all(now));
    let mut found: Vec<String> = of_others(was)
        .into_iter()
        .filter(|(id, to)| has.get(id) != Some(to))
        .map(|(id, to)| format!("{id}: {to}, {:?}", has.get(&id)))
        .collect();
    let came = of_others(now).into_iter();
    let came = came.filter(|(id, _)| !had.contains_key(id));
    found.extend(came.map(|(id, to)| format!("{id} came, to {to}")));
    found
}

/// Whatever a person changes in a complete workflow, every other box leads
/// where it did, and none comes or goes untold.
#[test]
fn a_change_leaves_every_other_box_as_it_is() {
    let mut numbers = Numbers(0x0827_2026_1228);
    let (mut made, mut refused, mut found) = (0, 0, Vec::new());
    for (name, old, platform) in every_workflow() {
        let old = switched_on(|| whole(&old));
        let offered = offered(&old);
        for _ in 0..12 {
            let edit = &offered[numbers.below(offered.len())];
            let Ok(edited) = switched_on(|| made_to(&old, edit, platform)) else {
                refused += 1;
                continue;
            };
            made += 1;
            let mut its = BTreeSet::new();
            names_exits(edit, &mut its);
            if let Edit::RemoveExit { exit } = edit {
                its.insert(exit.clone());
            }
            if let Told::RemovedWith { exits, .. } = edited.told {
                its.extend(exits);
            }
            let new = edited.workflow.exits.iter();
            let new = new.filter(|exit| exit.id.starts_with('w'));
            let new = new.filter(|exit| old.exits.iter().all(|one| one.id != exit.id));
            its.extend(new.map(|exit| exit.id.clone()));
            let its: Vec<&str> = its.iter().map(String::as_str).collect();
            let others = others_changed(&old, &edited.workflow, &its);
            if !others.is_empty() {
                found.push(format!("{name}: {edit:?}: {others:?}"));
            }
        }
    }
    println!("{made} made, {refused} refused");
    assert!(made > refused / 4, "{made} made, {refused} refused");
    for line in found.iter().take(20) {
        println!("{}", line.chars().take(500).collect::<String>());
    }
    assert!(found.is_empty(), "{} of {made} change others", found.len());
}

/// A box with which the circles that wait couldn't stay is refused; it takes
/// none of them from the others.
#[test]
fn a_box_that_can_t_come_takes_no_waiting_state_from_the_others() {
    let old = switched_on(|| whole(&factory(Macos)));
    assert!(!made(&old).is_empty());
    match switched_on(|| made_to(&old, &only_with_the_end_s_key_down(), Macos)) {
        Err(refused) => assert!(refused.code.contains("release-without-press"), "{refused}"),
        Ok(edited) => {
            let new: Vec<&str> = edited
                .workflow
                .exits
                .iter()
                .map(|exit| exit.id.as_str())
                .collect();
            let new: Vec<&str> = new.into_iter().filter(|id| id.starts_with('w')).collect();
            let others = others_changed(&old, &edited.workflow, &new);
            panic!("stored, and at other boxes: {others:?}");
        }
    }
}

/// Where the ends of an older workflow lead to rest with their key down, they
/// go on doing so once the box is gone that kept it from being completed.
#[test]
fn a_box_taken_away_gives_no_other_box_a_waiting_state() {
    let changed = switched_off(|| made_to(&factory(Macos), &only_with_the_end_s_key_down(), Macos));
    let old = switched_on(|| whole(&changed.unwrap().workflow));
    assert!(made(&old).is_empty(), "one that can't be completed");
    let press = found(&old, REST, On::Press, FREE);
    let gone: Vec<String> = old
        .exits_from(press.to)
        .map(|exit| exit.id.clone())
        .collect();
    let mut gone: Vec<&str> = gone.iter().map(String::as_str).collect();
    gone.push(&press.id);
    let exit = press.id.clone();
    let edited = switched_on(|| made_to(&old, &Edit::RemoveExit { exit }, Macos)).unwrap();
    assert_eq!(
        others_changed(&old, &edited.workflow, &gone),
        Vec::<String>::new()
    );
    // Nor does the next change of another box.
    let next = switched_on(|| made_to(&edited.workflow, &Edit::SetHoldMs { ms: 450 }, Macos));
    assert_eq!(
        others_changed(&edited.workflow, &next.unwrap().workflow, &[]),
        Vec::<String>::new()
    );
}
