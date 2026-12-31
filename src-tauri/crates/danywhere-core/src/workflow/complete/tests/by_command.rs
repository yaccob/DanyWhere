//! Where a command from outside that ends a recording with a key down leads to
//! a state one of the picture's own lines leads to, and that nothing happens
//! otherwise there than in one made for the command alone.

use std::collections::{HashSet, VecDeque};
use std::sync::Arc;

use super::*;
use crate::workflow::evaluator::{Answer, Evaluator, Happening, Place};
use crate::workflow::registration::by_state::KeysNow;
use crate::workflow::runnable::Runnable;

/// `old` complete with a state of its own for whatever keys a command leaves
/// down: each command's end is drawn a second time, for any other key, which
/// leaves the same ones down, and taken away again.
fn with_states_of_their_own(old: &Workflow) -> Workflow {
    let mut twice = old.clone();
    let ends = old.exits.iter();
    let ends = ends.filter(|exit| exit.on == On::Command && exit.to == REST);
    twice.exits.extend(ends.map(|exit| Exit {
        id: format!("twin-{}", exit.id),
        on: On::Press,
        keys: Some(OTHER_KEY.to_string()),
        ..exit.clone()
    }));
    let mut complete = completed(&twice, |_| true).unwrap();
    let twins: Vec<Exit> = complete
        .exits
        .extract_if(.., |exit| exit.id.starts_with("twin-"))
        .collect();
    for twin in twins {
        let of = twin.id.trim_start_matches("twin-");
        let mut exits = complete.exits.iter_mut();
        exits.find(|exit| exit.id == of).unwrap().to = twin.to;
    }
    complete
}

/// The states of `workflow` that wait and that no line leads into.
fn by_commands_alone(workflow: &Workflow) -> Vec<u32> {
    let mut waits = made(workflow);
    waits.retain(|circle| {
        let mut into = workflow.exits.iter().filter(|exit| exit.to == *circle);
        into.all(|exit| exit.on == On::Command)
    });
    waits
}

/// What a run by the rules is asked with.
struct Side {
    waits: Vec<u32>,
    evaluator: Evaluator,
}

impl Side {
    fn of(workflow: &Workflow) -> Self {
        let runnable = Arc::new(Runnable::of(workflow));
        Self {
            waits: made(workflow),
            evaluator: Evaluator::of(workflow).where_they_run(runnable),
        }
    }

    /// Its state as a person knows it: one that only waits is rest.
    fn state(&self, place: &Place) -> u32 {
        match self.waits.contains(&place.state) {
            true => REST,
            false => place.state,
        }
    }

    /// Everything the app takes from an answer, but the name of the state.
    fn told(&self, answer: &Answer, platform: KeyPlatform) -> impl PartialEq + std::fmt::Debug {
        let place = &answer.place;
        let steps: Vec<Step> = answer.acts.iter().map(|act| act.step.clone()).collect();
        let held: Vec<String> = place.down.iter().map(|one| one.reported.clone()).collect();
        let registered = KeysNow::at(&self.evaluator, place, &held, platform);
        (
            (self.state(place), steps, answer.to_app),
            (answer.let_go.clone(), answer.refused.clone()),
            (answer.drops_the_work, answer.next_hold.clone()),
            (held, registered, self.evaluator.release_waits(place)),
        )
    }
}

/// Follows every row of events through both, at most `most` places, the
/// shortest rows first, and holds that each does the same; how many places and
/// how many of them are in a state only a command leads to in `was`.
fn plays_alike(name: &str, was: &Workflow, is: &Workflow, platform: KeyPlatform) -> (usize, usize) {
    let alone = by_commands_alone(was);
    let mut pressed: Vec<&str> = Vec::new();
    for exit in was.exits.iter().filter(|exit| exit.on == On::Press) {
        let keys = exit.keys.as_deref().unwrap();
        if !pressed.contains(&keys) {
            pressed.push(if keys == OTHER_KEY { "f19" } else { keys });
        }
    }
    let (a, b) = (Side::of(was), Side::of(is));
    let still = |mut place: Place| {
        place.down.iter_mut().for_each(|down| down.since_ms = 0);
        place
    };
    let begin = (Place::rest(), Place::rest());
    let mut known = HashSet::from([begin.clone()]);
    let mut open = VecDeque::from([(begin, Vec::<Happening>::new())]);
    let (mut places, mut in_alone) = (0, 0);
    while let Some(((at_a, at_b), row)) = open.pop_front() {
        places += 1;
        in_alone += usize::from(alone.contains(&at_a.state));
        let mut events = vec![
            (Happening::Command("toggle".to_string()), 1),
            (Happening::Command("toggle_post_process".to_string()), 1),
            (Happening::Cancel, 1),
            (Happening::Fail, 1),
            (Happening::Reset, 1),
            (Happening::Away, 1),
        ];
        for keys in &pressed {
            let mut down = at_a.down.iter();
            let is_down = down.any(|down| main_key(&down.reported) == main_key(keys));
            let keys = keys.to_string();
            match is_down {
                true => events.push((Happening::PressAnew(keys), 1)),
                false if at_a.down.len() < 3 => events.push((Happening::Press(keys), 1)),
                false => {}
            }
        }
        for down in &at_a.down {
            events.push((Happening::Release(down.reported.clone()), 1));
        }
        if let Some(next) = a.evaluator.next_hold(&at_a) {
            events.push((Happening::TimePassed, next.at_ms));
        }
        for (event, now) in events {
            let of_a = a.evaluator.step(&at_a, &event, now);
            let of_b = b.evaluator.step(&at_b, &event, now);
            let mut row = row.clone();
            row.push(event);
            let (told_a, told_b) = (a.told(&of_a, platform), b.told(&of_b, platform));
            assert!(told_a == told_b, "{name}: {row:?}\n{told_a:?}\n{told_b:?}");
            let next = (still(of_a.place), still(of_b.place));
            if known.insert(next.clone()) {
                open.push_back((next, row));
            }
        }
    }
    (places, in_alone)
}

#[test]
fn a_command_does_the_same_where_a_key_s_state_waits_for_it() {
    let (mut all, mut saved) = (0, Vec::new());
    for context in every_context() {
        let (platform, library) = (context.platform, context.library);
        for template in Template::ALL {
            let name = format!("{template:?} on {platform:?} with {library:?}");
            let old = of_template(template, platform, library).workflow;
            let (was, is) = (with_states_of_their_own(&old), complete(&old));
            assert_eq!(by_commands_alone(&is), Vec::<u32>::new(), "{name}");
            let (places, in_alone) = plays_alike(&name, &was, &is, platform);
            println!("{name}: {places} places, {in_alone} where only a command leads");
            all += places;
            if !by_commands_alone(&was).is_empty() {
                assert!(in_alone > 0, "{name}");
                saved.push(name);
            }
        }
    }
    println!("{all} places");
    // Linux with each library that takes keys, and separate keys elsewhere.
    assert_eq!(saved.len(), 3 * 2 + 2 * 2, "{saved:#?}");
}
