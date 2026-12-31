//! What completing changes and what it leaves, and the ways laid down for
//! complete workflows.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::json;

use super::super::run::{next_due, step, Event, Position};
use super::super::tests::{ending, every_context, exit};
use super::*;
use crate::append_text::KeyPlatform::{self, Linux, Macos, Windows};
use crate::profiles::ProfileValues;
use crate::settings::KeyboardImplementation;
use crate::workflow::change::apply;
use crate::workflow::edit::EditContext;
use crate::workflow::model::{Action, OTHER_KEY};
use crate::workflow::numbers::in_reading_order;
use crate::workflow::templates::Template;
use crate::workflow::{from_lists, CheckContext, Made, Step, TOGGLE};

mod as_before;
mod built;
mod by_command;

fn of_template(template: Template, platform: KeyPlatform, library: KeyboardImplementation) -> Made {
    let lists = template.lists(platform);
    let values = ProfileValues {
        start_keys: lists.start_keys,
        hold_keys: lists.hold_keys,
        end_keys: lists.end_keys,
        instruction_keys: lists.instruction_keys,
        ..ProfileValues::from_settings(&crate::settings::get_default_settings())
    };
    from_lists(&values, 300, platform, library)
}

/// The factory's workflow on `platform` as an older file has it.
pub(super) fn factory(platform: KeyPlatform) -> Workflow {
    let library = KeyboardImplementation::factory_on(platform);
    of_template(Template::OneKeyTapPostProcesses, platform, library).workflow
}

/// `workflow`, the factory's, with the numbers its picture has.
fn numbered(workflow: &Workflow, platform: KeyPlatform) -> Workflow {
    let library = KeyboardImplementation::factory_on(platform);
    in_reading_order(workflow, platform, library)
}

/// The factory's keys on macOS with ⌃F9 to a circle of its own and back, in
/// which T starts and ends: drawn before a release was asked for.
pub(super) fn example() -> Workflow {
    let mut workflow = factory(Macos);
    let top = workflow.circle_numbers().into_iter().max().unwrap();
    let (named, records) = (top + 1, top + 2);
    for (id, from, keys, to, steps) in [
        ("u1", REST, "ctrl+f9", named, Vec::new()),
        ("u2", named, "ctrl+f9", REST, Vec::new()),
        ("u3", named, "t", records, start()),
        ("u4", records, "t", named, ending()),
    ] {
        let drawn = exit(id, from, On::Press, Some(keys), to, steps);
        workflow.exits.push(drawn);
    }
    let name = "Dictate with T".to_string();
    workflow.circle_names.insert(named, name);
    workflow
}

fn start() -> Vec<Step> {
    vec![Step::of(Action::StartRecording)]
}

/// The two workflows laid down with every way through them.
fn laid_down() -> [(Workflow, Vec<Vec<Value>>); 2] {
    let cases: Value = serde_json::from_str(include_str!("../tests/rules_cases.json")).unwrap();
    let factory: Value = serde_json::from_str(include_str!("../factory-macos.json")).unwrap();
    let case = |name: &str| {
        let mut cases = cases["cases"].as_array().unwrap().iter();
        let found = cases.find(|case| case["workflow"] == name && case.get("at_work").is_none());
        found.unwrap().clone()
    };
    let ways = |case: &Value| serde_json::from_value(case["ways"].clone()).unwrap();
    let (macos_s, f9_and_t) = (case("factory-macos"), case("f9-and-t"));
    let mut with_t = factory.clone();
    for field in ["exits", "circle_names"] {
        with_t[field] = f9_and_t[field].clone();
    }
    [
        (Workflow::from_json(&factory).unwrap(), ways(&macos_s)),
        (Workflow::from_json(&with_t).unwrap(), ways(&f9_and_t)),
    ]
}

/// Every workflow in `value`, however deep.
fn workflows_in(value: &Value, found: &mut Vec<Workflow>) {
    if value.get("exits").is_some() && value.get("format").is_some() {
        found.extend(Workflow::from_json(value).ok());
    }
    match value {
        Value::Object(fields) => fields.values().for_each(|v| workflows_in(v, found)),
        Value::Array(values) => values.iter().for_each(|v| workflows_in(v, found)),
        _ => {}
    }
}

/// The workflows of the kept settings files and of the page's test data.
fn in_files() -> Vec<(String, Workflow)> {
    let core = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut open = vec![
        core.join("../danywhere-storage/settings-files"),
        core.join("../../../src/components/settings/workflow/testdata"),
    ];
    let mut all = Vec::new();
    while let Some(folder) = open.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                open.push(path);
            } else if path
                .extension()
                .is_some_and(|extension| extension == "json")
            {
                let text = std::fs::read_to_string(&path).unwrap();
                let mut found = Vec::new();
                workflows_in(&serde_json::from_str(&text).unwrap(), &mut found);
                let name = path.display().to_string();
                all.extend(found.into_iter().map(|one| (name.clone(), one)));
            }
        }
    }
    all
}

/// Every older workflow that the lists, the templates, the files and the
/// example make, each with a name.
pub(super) fn older() -> Vec<(String, Workflow)> {
    let mut all = vec![
        ("example".to_string(), example()),
        ("built by hand".to_string(), built::built()),
    ];
    for context in every_context() {
        for template in Template::ALL {
            let made = of_template(template, context.platform, context.library);
            let name = format!("{template:?} on {context:?}");
            if let Some(extra) = template.extra(&made) {
                let checks = CheckContext::new(context.platform, context.library);
                let lists = &made;
                let context = EditContext { checks, lists };
                let edited = testing::switched_off(|| apply(&made.workflow, &extra, &context));
                all.push((format!("{name} with ⌃⇧I"), edited.unwrap().workflow));
            }
            all.push((name, made.workflow));
        }
    }
    let files = in_files();
    assert!(files.len() > 1, "{} workflows in files", files.len());
    all.extend(files);
    all
}

fn main_key(keys: &str) -> String {
    keys.rsplit('+').next().unwrap().to_string()
}

/// The exits into rest that leave a key down on some way, found by following
/// every way with every key, without the code under test. A key whose
/// release its circle has no exit for may have gone up, and counts as up.
fn into_rest_with_a_key_down(workflow: &Workflow) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut known: BTreeSet<(u32, BTreeSet<String>)> = BTreeSet::new();
    let mut open = vec![(REST, BTreeSet::new())];
    while let Some((circle, mut held)) = open.pop() {
        let waited: BTreeSet<String> = workflow
            .exits_from(circle)
            .filter(|exit| exit.on == On::Release)
            .map(|exit| main_key(exit.keys.as_deref().unwrap()))
            .collect();
        held.retain(|key| waited.contains(key));
        if !known.insert((circle, held.clone())) {
            continue;
        }
        for exit in workflow.exits_from(circle) {
            let key = main_key(exit.keys.as_deref().unwrap());
            let mut after = held.clone();
            match exit.on {
                On::Press if key == OTHER_KEY => {}
                On::Press if !after.insert(key.clone()) => continue,
                On::Release if !after.remove(&key) => continue,
                On::Time if !held.contains(&key) => continue,
                _ => {}
            }
            for step in exit.steps.iter().filter(|s| s.action == Action::PassKey) {
                after.remove(&main_key(step.key.as_deref().unwrap()));
            }
            let nothing = exit.from == REST && exit.steps.is_empty();
            if exit.to == REST && !after.is_empty() && !nothing {
                found.insert(exit.id.clone());
            }
            open.push((exit.to, after));
        }
    }
    found
}

#[test]
fn the_factory_s_workflow_reaches_rest_with_no_key_down() {
    let mut before = Vec::new();
    for platform in [Macos, Windows, Linux] {
        let workflow = factory(platform);
        before.push(into_rest_with_a_key_down(&workflow).len());
        let after = into_rest_with_a_key_down(&complete(&workflow));
        assert_eq!(after, BTreeSet::new(), "{platform:?}");
    }
    // The older ones do: this is what completing is for.
    assert_eq!(before, [23, 23, 14]);
}

#[test]
fn nothing_is_completed_while_the_run_can_t_carry_it_out() {
    testing::switched_off(|| {
        let old = factory(Macos);
        assert_eq!((whole(&old), anew(&old)), (old.clone(), old));
    });
}

#[test]
fn windows_and_linux_have_the_factory_s_workflow_laid_down_beside_macos_s() {
    let files = [
        (Windows, include_str!("../factory-windows.json")),
        (Linux, include_str!("../factory-linux.json")),
    ];
    let mut differ = Vec::new();
    for (platform, file) in files {
        let mut completed = numbered(&complete(&factory(platform)), platform);
        completed.extra.clear();
        let wanted: Value = serde_json::from_str(file).unwrap();
        if completed.to_json() != wanted {
            println!("{platform:?} {}", completed.to_json());
            differ.push(platform);
        }
    }
    assert_eq!(differ, []);
}

#[test]
fn macos_s_factory_workflow_is_the_one_laid_down() {
    let [(wanted, _), _] = laid_down();
    let completed = numbered(&complete(&factory(Macos)), Macos);
    let differ: Vec<_> = (0..completed.exits.len().max(wanted.exits.len()))
        .map(|at| (completed.exits.get(at), wanted.exits.get(at)))
        .filter(|(is, wanted)| is != wanted)
        .collect();
    assert!(differ.is_empty(), "{differ:#?}");
    assert_eq!(completed.hold_ms, wanted.hold_ms);
    assert_eq!(completed.defaults, wanted.defaults);
    assert_eq!(completed.extra[COMPLETE], json!([12, 13, 14]));
}

#[test]
fn completing_changes_only_where_the_ways_into_rest_lead() {
    for (name, old) in older() {
        let new = complete(&old);
        assert_eq!(into_rest_with_a_key_down(&new), BTreeSet::new(), "{name}");
        let made = made(&new);
        let numbers = old.circle_numbers();
        assert!(made.iter().all(|nr| !numbers.contains(nr)), "{name}");
        let (kept, further) = new.exits.split_at(old.exits.len());
        for (is, was) in kept.iter().zip(&old.exits) {
            let to = if made.contains(&is.to) { REST } else { is.to };
            assert_eq!(Exit { to, ..is.clone() }, *was, "{name}");
        }
        assert!(
            further.iter().all(|exit| made.contains(&exit.from)),
            "{name}"
        );
        assert_eq!(new.circle_names, old.circle_names, "{name}");
    }
}

#[test]
fn a_complete_workflow_stays_as_it_is_letter_for_letter() {
    let text = |workflow: &Workflow| serde_json::to_string(&workflow.to_json()).unwrap();
    for (name, old) in older() {
        let once = complete(&old);
        testing::switched_on(|| assert_eq!(text(&whole(&once)), text(&once), "{name}"));
        assert_eq!(text(&complete(&once)), text(&once), "{name}");
    }
    // One laid down gets the mark alone.
    for (wanted, _) in laid_down() {
        let mut completed = complete(&wanted);
        assert_eq!(completed.extra.remove(COMPLETE), Some(json!([])));
        assert_eq!(text(&completed), text(&wanted));
    }
}

/// What the exits of `workflow` do, but for a release that does nothing where
/// it is, which completing leaves out. The ids of the releases in a circle
/// that was made, and of those that come back to rest from there, are left
/// out: they are given anew.
fn does(workflow: &Workflow) -> BTreeSet<String> {
    let at_rest = |exit: &Exit| exit.from == REST && exit.on == On::Release;
    let made = made(workflow);
    let nothing =
        |exit: &Exit| exit.on == On::Release && exit.to == exit.from && exit.steps.is_empty();
    let exits = workflow.exits.iter().filter(|exit| !nothing(exit));
    let told = exits.map(|exit| {
        let mut exit = exit.clone();
        if at_rest(&exit) || made.contains(&exit.from) {
            exit.id.clear();
        }
        format!("{exit:?}")
    });
    told.collect()
}

/// `old`, complete, is `old` again where the coordinator decides, and the
/// same complete one once the rules decide again.
fn there_and_back(name: &str, old: &Workflow) {
    let new = complete(old);
    let back = testing::switched_off(|| whole(&new));
    assert_eq!(does(&back), does(old), "{name}");
    assert_eq!(back.circle_names, old.circle_names, "{name}");
    assert_eq!(back.extra, old.extra, "{name}");
    let again = testing::switched_on(|| whole(&back));
    assert_eq!(does(&again), does(&new), "{name}");
}

/// The way back: a file's complete workflow, read where the coordinator
/// decides, is the one it was made from.
#[test]
fn where_the_coordinator_decides_a_complete_workflow_is_the_older_one() {
    for (name, old) in older() {
        there_and_back(&name, &old);
    }
}

/// What completing does where a person drew what no list makes, one small
/// workflow for each.
#[test]
fn what_only_a_person_draws_is_complete_afterwards_and_comes_back_as_it_was() {
    let cases = [
        (
            "two keys down, and either goes up first",
            vec![
                exit("x1", 0, On::Press, Some("b"), 1, start()),
                ends("x2", 1, On::Press, "c", 0),
                no_steps("x3", 1, On::Release, "b", 2),
                ends("x4", 2, On::Press, "c", 0),
            ],
            &[
                "x1 0 press b 1",
                "x2 1 press c 3",
                "x3 1 release b 2",
                "x4 2 press c 4",
                "x5 3 release b 4",
                "x6 3 release c 5",
                "x7 4 release c 0",
                "x8 5 release b 0",
            ][..],
        ),
        (
            "rest did something as the end key went up",
            vec![
                exit("x1", 0, On::Press, Some("b"), 1, start()),
                ends("x2", 1, On::Press, "b", 0),
                exit("x3", 0, On::Release, Some("b"), 1, start()),
            ],
            &["x1 0 press b 1", "x2 1 press b 2", "x4 2 release b 1"],
        ),
        (
            "the next recording heard the end key go up, and did nothing",
            vec![
                exit("x1", 0, On::Press, Some("t"), 1, start()),
                ends("x2", 1, On::Press, "b", 0),
                no_steps("x3", 1, On::Release, "b", 1),
                exit("x4", 0, On::Press, Some("b"), 2, start()),
                ends("x5", 2, On::Press, "b", 0),
            ],
            &[
                "x1 0 press t 1",
                "x2 1 press b 3",
                "x4 0 press b 2",
                "x5 2 press b 3",
                "x6 3 release b 0",
            ],
        ),
    ];
    for (name, exits, wanted) in cases {
        let old = with(exits);
        let new = complete(&old);
        assert_eq!(told(&new), wanted, "{name}");
        assert_eq!(into_rest_with_a_key_down(&new), BTreeSet::new(), "{name}");
        assert_eq!(complete(&new), new, "{name}: twice");
        there_and_back(name, &old);
    }
}

/// Where completing would take something away or bring an error, the workflow
/// stays as it was, unmarked.
#[test]
fn a_workflow_completing_would_harm_stays_as_it_was() {
    // B ends, T starts anew with B still down, and B's release leads on.
    let leads_on = vec![
        exit("x1", 0, On::Press, Some("t"), 1, start()),
        ends("x2", 1, On::Press, "b", 0),
        no_steps("x3", 1, On::Release, "b", 2),
        ends("x4", 2, On::Press, "b", 0),
    ];
    // At rest B starts, too: no press of it is left the release could be of.
    let mut starts_too = leads_on.clone();
    starts_too.push(exit("x5", 0, On::Press, Some("b"), 3, start()));
    starts_too.push(ends("x6", 3, On::Press, "b", 0));
    let cases = [
        (r#"Brings("unreachable")"#, leads_on),
        (r#"Loses("x3")"#, starts_too),
    ];
    for (why, exits) in cases {
        let old = with(exits);
        assert_eq!(testing::stays(&old).as_deref(), Some(why));
        assert_eq!(complete(&old), old, "{why}");
    }
}

#[test]
fn what_a_person_drew_in_a_circle_that_waits_stays_on_the_way_back() {
    let whole = |workflow: &Workflow| testing::switched_off(|| whole(workflow));
    // C goes up, then B: 3 waits for both, 4 and 5 for the one left.
    let complete = complete(&with(vec![
        exit("x1", 0, On::Press, Some("b"), 1, start()),
        ends("x2", 1, On::Press, "c", 0),
        no_steps("x3", 1, On::Release, "b", 2),
        ends("x4", 2, On::Press, "c", 0),
    ]));
    let before = [
        "x1 0 press b 1",
        "x2 1 press c 0",
        "x3 1 release b 2",
        "x4 2 press c 0",
    ];
    assert_eq!(complete.extra[COMPLETE], json!([3, 4, 5]));
    assert_eq!(told(&whole(&complete)), before);

    // One more release that only waits is as those that were made.
    let mut more = complete.clone();
    more.exits.push(no_steps("w1", 4, On::Release, "f9", 0));
    assert_eq!(told(&whole(&more)), before);

    // A start drawn in one that waits is the person's: it stays, with every
    // circle that leads into it, and the mark names neither any more.
    let mut drawn = complete.clone();
    drawn.extra.insert(COMPLETE.to_string(), json!([4]));
    let starts = exit("w1", 5, On::Press, Some("f9"), 1, start());
    drawn.exits.push(starts);
    let is = whole(&drawn);
    let stays: Vec<u32> = [3, 4, 5]
        .into_iter()
        .filter(|circle| is.exits_from(*circle).next().is_some())
        .collect();
    assert_eq!(stays, [3, 5], "{:?}", told(&is));
    assert!(!is_marked(&is));
}

#[test]
fn a_release_a_person_took_away_does_not_come_back() {
    testing::switched_on(|| {
        let mut workflow = whole(&factory(Macos));
        assert!(is_marked(&workflow));
        workflow.exits.pop();
        assert_eq!(whole(&workflow), workflow);
    });
}

/// Plays a way laid down through `workflow`: the steps of each exit taken,
/// and where it is with which keys down after each event.
fn played(workflow: &Workflow, way: &[Value]) -> (Vec<Vec<Step>>, Position) {
    let mut position = Position::rest();
    let mut now = 1_000;
    let mut steps = Vec::new();
    for event in way {
        let keys = event["keys"].as_str().unwrap();
        // Presses far enough apart that no other hold time passes unasked.
        now += if event["on"] == "press" { 100 } else { 1 };
        let event = match event["on"].as_str().unwrap() {
            "press" => Event::Press(keys),
            "release" => Event::Release(keys),
            _ => {
                now = next_due(workflow, &position).expect("a hold time runs");
                Event::Tick
            }
        };
        let ran = step(workflow, &position, event, now);
        let taken = ran.taken.iter().map(|exit| exit.steps.clone());
        steps.extend(taken.filter(|steps| !steps.is_empty()));
        position = ran.position;
    }
    (steps, position)
}

#[test]
fn every_way_laid_down_does_what_the_older_workflow_does() {
    let [factory_s, with_t] = laid_down();
    for ((wanted, ways), old) in [(factory_s, factory(Macos)), (with_t, example())] {
        let completed = complete(&old);
        for way in &ways {
            let (does, position) = played(&wanted, way);
            assert_eq!(position, Position::rest(), "{way:?}");
            // ⌃F9 switches at its press in the older example, at its release
            // in the other: what is recorded and done is the same.
            assert_eq!(played(&old, way).0, does, "{way:?}");
            assert_eq!(played(&completed, way), (does, position), "{way:?}");
        }
    }
}

fn no_steps(id: &str, from: u32, on: On, keys: &str, to: u32) -> Exit {
    exit(id, from, on, Some(keys), to, Vec::new())
}

fn ends(id: &str, from: u32, on: On, keys: &str, to: u32) -> Exit {
    exit(id, from, on, Some(keys), to, ending())
}

fn with(exits: Vec<Exit>) -> Workflow {
    Workflow {
        exits,
        ..Workflow::new(300)
    }
}

/// The exits as `id from event key to`.
fn told(workflow: &Workflow) -> Vec<String> {
    let told = |exit: &Exit| {
        let keys = exit.keys.as_deref().unwrap_or_default();
        let on = exit.on.name();
        format!("{} {} {on} {keys} {}", exit.id, exit.from, exit.to)
    };
    workflow.exits.iter().map(told).collect()
}

#[test]
fn a_key_that_may_have_gone_up_is_not_waited_for() {
    // T starts, nothing says what its release does: B ends with T down or up.
    let completed = complete(&with(vec![
        exit("x1", 0, On::Press, Some("t"), 1, start()),
        ends("x2", 1, On::Press, "b", 0),
        no_steps("x3", 0, On::Press, "f9", 0),
    ]));
    assert_eq!(
        told(&completed),
        [
            "x1 0 press t 1",
            "x2 1 press b 2",
            "x3 0 press f9 0",
            "x4 2 release b 0",
        ]
    );
}

#[test]
fn a_key_is_let_go_of_as_the_combination_it_was_pressed_as() {
    let completed = complete(&with(vec![
        exit("x1", 0, On::Command, Some(TOGGLE), 1, start()),
        ends("x2", 1, On::Press, "ctrl+space", 0),
        ends("x3", 1, On::Press, "ctrl+shift+space", 0),
    ]));
    assert_eq!(
        told(&completed)[1..],
        [
            "x2 1 press ctrl+space 2",
            "x3 1 press ctrl+shift+space 3",
            "x4 2 release ctrl+space 0",
            "x5 3 release ctrl+shift+space 0",
        ]
    );
}

#[test]
fn an_exit_added_later_uses_the_circle_that_waits_for_its_key() {
    let mut workflow = complete(&with(vec![
        exit("x1", 0, On::Press, Some("t"), 1, start()),
        ends("x2", 1, On::Press, "b", 0),
    ]));
    workflow.exits.push(no_steps("w1", 1, On::Press, "b", 0));
    let completed = complete(&workflow);
    assert_eq!(told(&completed).last().unwrap(), "w1 1 press b 2");
    assert_eq!(completed.extra[COMPLETE], json!([2]));
}

/// The keys a press leaves down by the exits' names, to be sure that the
/// circles wait for what the pictures laid down say.
#[test]
fn each_circle_that_waits_waits_for_the_keys_laid_down() {
    let new = complete(&factory(Macos));
    let mut waits: BTreeMap<u32, Vec<&str>> = BTreeMap::new();
    for exit in new
        .exits
        .iter()
        .filter(|exit| made(&new).contains(&exit.from))
    {
        waits
            .entry(exit.from)
            .or_default()
            .push(exit.keys.as_deref().unwrap());
    }
    let wanted = [
        (12, vec!["ctrl+space", "tab"]),
        (13, vec!["tab"]),
        (14, vec!["ctrl+space"]),
    ];
    assert_eq!(waits, BTreeMap::from(wanted));
}
