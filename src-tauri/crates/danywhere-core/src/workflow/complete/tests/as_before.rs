//! What a completed workflow does beside the older one, event by event: the
//! same steps in the same order, and rest again once every key is up. While
//! a key that led to rest is down only its release is played: another key
//! that starts something there has to wait for it.

use super::*;
use crate::workflow::run::Held as Key;
use crate::workflow::{check, errors};

/// Plays `events` random events through both and says where they part.
fn parts_at(
    old: &Workflow,
    new: &Workflow,
    numbers: &mut Numbers,
    events: usize,
) -> Option<String> {
    let waits = made(new);
    let mut keys: Vec<&str> = old
        .exits
        .iter()
        .filter(|exit| exit.on != On::Command)
        .filter_map(|exit| exit.keys.as_deref())
        .filter(|keys| *keys != OTHER_KEY)
        .collect();
    keys.extend(["f9", "ctrl+f9", "q"]);
    let (mut was, mut is) = (Position::rest(), Position::rest());
    let mut now = 1_000;
    let mut played: Vec<String> = Vec::new();
    for _ in 0..events {
        let waiting = waits.contains(&is.circle);
        let down: Vec<String> = was.held.iter().map(|key: &Key| key.keys.clone()).collect();
        if waiting && down.is_empty() {
            return Some(format!("{played:?}: waits with every key up"));
        }
        let choice = numbers.below(10);
        let release = !down.is_empty() && (waiting || choice < 4);
        // A modifier alone may go up before the key it was pressed with.
        let modifier = numbers.below(6) == 0;
        let pressed = keys[numbers.below(keys.len())];
        let let_go = down.get(numbers.below(down.len().max(1)));
        now += 1 + numbers.below(90) as u64;
        // A hold time that passes by then comes first, on its own: it may be
        // what leads to a state that waits.
        let due = next_due(old, &was).filter(|due| *due <= now);
        now = due.unwrap_or(now);
        let event = match let_go {
            _ if due.is_some() => Event::Tick,
            Some(_) if release && modifier => Event::Release("ctrl"),
            Some(key) if release => Event::Release(key),
            _ if choice < 8 => Event::Press(pressed),
            _ if choice == 8 => Event::Command(TOGGLE),
            _ => {
                now = next_due(old, &was).unwrap_or(now).max(now);
                Event::Tick
            }
        };
        played.push(format!("{event:?} at {now}"));
        let (old_ran, new_ran) = (step(old, &was, event, now), step(new, &is, event, now));
        let does = |taken: &[&Exit]| {
            let doing = taken.iter().filter(|exit| !exit.steps.is_empty());
            doing
                .map(|exit| (exit.steps.clone(), exit.pieces.clone()))
                .collect::<Vec<_>>()
        };
        let (before, after) = (does(&old_ran.taken), does(&new_ran.taken));
        if before != after {
            return Some(format!("{played:?}: {before:?} before, {after:?} now"));
        }
        (was, is) = (old_ran.position, new_ran.position);
        let same = is.circle == was.circle || waits.contains(&is.circle) && was.circle == REST;
        if !same {
            let (was, is) = (was.circle, is.circle);
            return Some(format!("{played:?}: circle {was} before, {is} now"));
        }
    }
    None
}

/// `workflow` with one to four exits more or fewer, those a person could
/// draw: between circles there are, a new one, and rest.
fn changed(workflow: &Workflow, numbers: &mut Numbers) -> Workflow {
    const KEYS: [&str; 7] = ["f9", "ctrl+f9", "t", "tab", "ctrl+space", "escape", "ctrl"];
    let mut workflow = workflow.clone();
    for index in 0..1 + numbers.below(4) {
        let mut circles = workflow.circle_numbers();
        circles.push(circles.iter().max().unwrap() + 1);
        if numbers.below(4) == 0 && workflow.exits.len() > 1 {
            let away = numbers.below(workflow.exits.len());
            workflow.exits.remove(away);
            continue;
        }
        let from = circles[numbers.below(circles.len())];
        let to = [REST, circles[numbers.below(circles.len())]][numbers.below(2)];
        let on = [On::Press, On::Press, On::Release, On::Time][numbers.below(4)].clone();
        let steps = [Vec::new(), start(), ending()][numbers.below(3)].clone();
        let key = KEYS[numbers.below(KEYS.len())];
        let drawn = exit(&format!("d{index}"), from, on, Some(key), to, steps);
        workflow.exits.push(drawn);
    }
    workflow
}

/// Where the two answers to "which keys are down in this circle, whichever way
/// leads into it" differ, the walk's and [`Down::of`]'s: circle, walk, here.
fn down_differs(workflow: &Workflow) -> Vec<(u32, Vec<String>, Vec<String>)> {
    let walk = crate::workflow::walk::surely_down_in(workflow);
    let here = Down::of(workflow).in_circle;
    let mut differ = Vec::new();
    for circle in workflow.circle_numbers() {
        let of_walk = walk.get(&circle);
        let of_here = here.get(&circle);
        let named: Vec<String> = of_here
            .map(names)
            .unwrap_or_default()
            .iter()
            .map(|key| key.name.clone())
            .collect();
        let read: Vec<Keys> = named.iter().filter_map(|name| Keys::of(name)).collect();
        let theirs = of_walk.cloned().unwrap_or_default();
        let both = |a: &[Keys], b: &[Keys]| a.iter().all(|a| b.iter().any(|b| a.same_key(b)));
        if !both(&read, &theirs) || !both(&theirs, &read) {
            differ.push((circle, vec![format!("{theirs:?}")], named));
        }
    }
    differ
}

#[test]
fn the_walk_and_completing_know_the_same_keys_down() {
    let mut numbers = Numbers(0xd0_0827);
    let mut differ = Vec::new();
    let mut all = 0;
    for (name, old) in older() {
        for (what, workflow) in [("older", old.clone()), ("complete", complete(&old))] {
            all += 1;
            let found = down_differs(&workflow);
            if !found.is_empty() {
                differ.push(format!("{name}, {what}: {found:?}"));
            }
        }
    }
    let bases = [factory(Macos), factory(Linux), example(), built::built()];
    for case in 0..2_000 {
        let workflow = changed(&bases[case % bases.len()], &mut numbers);
        all += 1;
        let found = down_differs(&workflow);
        if !found.is_empty() {
            let drawn: Vec<_> = told(&workflow)
                .into_iter()
                .filter(|exit| exit.starts_with('d'))
                .collect();
            differ.push(format!("case {case} {drawn:?}: {found:?}"));
        }
    }
    for one in differ.iter().take(12) {
        println!("DOWN {}", one.chars().take(500).collect::<String>());
    }
    assert!(differ.is_empty(), "{} of {all}", differ.len());
}

/// Whether `workflow` runs as the app checks it on `platform`.
fn runs(workflow: &Workflow, platform: KeyPlatform) -> bool {
    let library = KeyboardImplementation::HandyKeys;
    errors(&check(workflow, &CheckContext::new(platform, library))).is_empty()
}

#[test]
fn what_people_had_does_the_same_once_complete() {
    let mut numbers = Numbers(0x795_2026_1227);
    let mut parted = Vec::new();
    for (name, old) in older() {
        let new = complete(&old);
        for _ in 0..12 {
            if let Some(why) = parts_at(&old, &new, &mut numbers, 40) {
                parted.push(format!("{name}: {why}"));
                break;
            }
        }
    }
    assert!(parted.is_empty(), "{}: {:#?}", parted.len(), parted.first());
}

#[test]
fn a_workflow_changed_at_random_does_the_same_once_complete() {
    let mut numbers = Numbers(0x5eed_0795);
    let bases = [factory(Macos), factory(Linux), example()];
    let (mut run, mut grown, mut parted) = (0, 0, Vec::new());
    for case in 0..6_000 {
        let old = changed(&bases[case % bases.len()], &mut numbers);
        if !runs(&old, Macos) {
            continue;
        }
        run += 1;
        let new = complete(&old);
        grown += usize::from(new.exits.len() > old.exits.len());
        // What a file holds after a change, read again as often as you like.
        let read = Workflow::from_json(&new.to_json()).unwrap();
        assert_eq!(complete(&read), new, "case {case}");
        if !runs(&new, Macos) {
            let context = CheckContext::new(Macos, KeyboardImplementation::HandyKeys);
            let problems = check(&new, &context);
            let drawn: Vec<String> =
                told(&new).split_off(bases[case % bases.len()].exits.len() - 4);
            parted.push(format!(
                "case {case} runs no more: {:?} {drawn:?}",
                errors(&problems)
            ));
            continue;
        }
        for _ in 0..15 {
            if let Some(why) = parts_at(&old, &new, &mut numbers, 40) {
                let drawn = told(&old).into_iter().filter(|exit| exit.starts_with('d'));
                let drawn: Vec<String> = drawn.collect();
                parted.push(format!("case {case} {drawn:?}: {why}"));
                break;
            }
        }
    }
    assert!(run > 400 && grown > 300, "{run} run, {grown} grown");
    assert!(
        parted.is_empty(),
        "{} of {run}: {:#?}",
        parted.len(),
        &parted[..parted.len().min(3)]
    );
}

/// What `events` do in `workflow`, each with the circle it leads to: rest for
/// one that waits for a release.
fn does(workflow: &Workflow, events: &[Event]) -> Vec<(Vec<Vec<Step>>, u32)> {
    let waits = made(workflow);
    let mut position = Position::rest();
    let mut does = Vec::new();
    for (event, now) in events.iter().zip((1_000..).step_by(50)) {
        let ran = step(workflow, &position, *event, now);
        let steps = ran.taken.iter().map(|exit| exit.steps.clone());
        let steps = steps.filter(|steps| !steps.is_empty()).collect();
        position = ran.position;
        let circle = position.circle;
        does.push((
            steps,
            if waits.contains(&circle) {
                REST
            } else {
                circle
            },
        ));
    }
    does
}

#[test]
fn a_release_drawn_at_rest_comes_beside_the_key_a_circle_waits_for() {
    for key in ["tab", "ctrl+space"] {
        let mut old = example();
        // The circle Ctrl+F9 leads to from rest, and back.
        let named = *old.circle_names.keys().max().unwrap();
        old.exits
            .push(no_steps("d0", REST, On::Release, key, named));
        assert!(runs(&old, Macos), "{key}");
        let events = [
            Event::Press("ctrl+f9"),
            Event::Release("ctrl+f9"),
            Event::Press(key),
            Event::Press("ctrl+f9"),
            Event::Release(key),
        ];
        let before = does(&old, &events);
        assert_eq!(before.last().unwrap().1, named, "{key}");
        assert_eq!(does(&complete(&old), &events), before, "{key}");
    }
}

#[test]
fn each_release_that_can_be_drawn_at_rest_does_the_same_once_complete() {
    let mut numbers = Numbers(0x0795_0e57);
    let (mut run, mut parted) = (0, Vec::new());
    let bases = [
        (Macos, factory(Macos)),
        (Windows, factory(Windows)),
        (Macos, example()),
    ];
    for (platform, base) in bases {
        let pressed = base.exits.iter().filter(|exit| exit.on == On::Press);
        let keys: BTreeSet<&str> = pressed.filter_map(|exit| exit.keys.as_deref()).collect();
        let mut circles = base.circle_numbers();
        circles.extend(base.free_circles().take(1));
        for (key, to) in keys
            .iter()
            .flat_map(|key| circles.iter().map(move |to| (*key, *to)))
        {
            for steps in [Vec::new(), start(), ending()] {
                let mut old = base.clone();
                let drawn = exit("d0", REST, On::Release, Some(key), to, steps);
                old.exits.push(drawn);
                if !runs(&old, platform) {
                    continue;
                }
                run += 1;
                let new = complete(&old);
                assert!(runs(&new, platform), "{key} to {to}");
                let why = (0..40).find_map(|_| parts_at(&old, &new, &mut numbers, 40));
                parted.extend(why.map(|why| format!("{platform:?} {key} to {to}: {why}")));
            }
        }
    }
    assert!(run > 30, "{run}");
    assert!(
        parted.is_empty(),
        "{} of {run}: {:#?}",
        parted.len(),
        &parted[..parted.len().min(3)]
    );
}

#[test]
fn a_circle_with_the_highest_number_there_is_keeps_it() {
    let top = u32::MAX;
    let completed = complete(&with(vec![
        exit("x1", 0, On::Command, Some(TOGGLE), top, start()),
        ends("x2", top, On::Press, "b", 0),
    ]));
    assert_eq!(
        told(&completed)[1..],
        [
            format!("x2 {top} press b 1"),
            "x3 1 release b 0".to_string()
        ]
    );
}

#[test]
fn a_mark_this_version_can_t_read_does_not_keep_a_workflow_as_it_was() {
    let mut old = factory(Macos);
    let wanted = complete(&old);
    for mark in [
        json!(null),
        json!("yes"),
        json!({"circles": [3]}),
        json!([-1]),
    ] {
        old.extra.insert(COMPLETE.to_string(), mark.clone());
        testing::switched_on(|| assert_eq!(whole(&old), wanted, "{mark}"));
    }
}
