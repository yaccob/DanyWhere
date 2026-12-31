//! Where a command from outside that ends a recording with a key down leads to
//! a state one of the picture's own lines leads to, and that nothing happens
//! otherwise there than in one made for the command alone.

use std::collections::{HashSet, VecDeque};
use std::sync::Arc;

use super::*;
use crate::workflow::edit::Edit;
use crate::workflow::evaluator::{Answer, Evaluator, Happening, Place};
use crate::workflow::registration::by_state::KeysNow;
use crate::workflow::runnable::Runnable;
use crate::workflow::tests::random_lists::{random_values, Numbers};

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
struct Side<'w> {
    workflow: &'w Workflow,
    waits: Vec<u32>,
    evaluator: Evaluator,
    runnable: Arc<Runnable>,
}

impl<'w> Side<'w> {
    fn of(workflow: &'w Workflow) -> Self {
        let runnable = Arc::new(Runnable::of(workflow));
        Self {
            workflow,
            waits: made(workflow),
            evaluator: Evaluator::of(workflow).where_they_run(runnable.clone()),
            runnable,
        }
    }

    /// Whether the page is told that `event`, a command, doesn't run at `place`,
    /// by the keys down that its state lets go of.
    fn says_it_stops(&self, place: &Place, event: &Happening) -> bool {
        let Happening::Command(name) = event else {
            return false;
        };
        let here: Vec<&Exit> = self.workflow.exits_from(place.state).collect();
        let let_go = |keys: &str| {
            let mut releases = here.iter().filter(|exit| exit.on == On::Release);
            releases.any(|exit| exit.keys.as_deref().map(main_key) == Some(main_key(keys)))
        };
        let down = place.down.iter().map(|down| &down.keys);
        let down: BTreeSet<&String> = down.filter(|keys| let_go(keys)).collect();
        let mut told = self.runnable.not_running().iter();
        told.any(|one| {
            let mut exits = here.iter().filter(|exit| exit.id == one.id);
            let is_it = |exit: &&Exit| exit.on == On::Command && exit.keys.as_ref() == Some(name);
            exits.any(is_it) && one.down.iter().collect::<BTreeSet<_>>() == down
        })
    }

    /// Its state as a person knows it: one that only waits is rest.
    fn state(&self, place: &Place) -> u32 {
        match self.waits.contains(&place.state) {
            true => REST,
            false => place.state,
        }
    }

    /// What `answer` does, whichever keys count as down after it.
    fn does(&self, answer: &Answer) -> impl PartialEq + std::fmt::Debug {
        let steps: Vec<Step> = answer.acts.iter().map(|act| act.step.clone()).collect();
        (
            (self.state(&answer.place), steps, answer.to_app),
            (answer.refused.clone(), answer.drops_the_work),
            answer.next_hold.clone(),
        )
    }

    /// The keys down after `answer` and what is registered then.
    fn keys(&self, answer: &Answer, platform: KeyPlatform) -> impl PartialEq + std::fmt::Debug {
        let place = &answer.place;
        let held: Vec<String> = place.down.iter().map(|one| one.reported.clone()).collect();
        let registered = KeysNow::at(&self.evaluator, place, &held, platform);
        let waits = self.evaluator.release_waits(place);
        (answer.let_go.clone(), held, registered, waits)
    }
}

/// How two runs are held against each other.
struct Alike {
    /// Also in which keys count as down and are registered. Where a state waits
    /// for one of two keys, the other counts as down until it is up.
    exactly: bool,
    /// Also where the release of a key is lost, and its next press comes.
    lost_releases: bool,
    /// At most this many places.
    most: usize,
}

/// Follows every row of events through both, as far as `alike` says, the
/// shortest rows first, and holds that each does the same; how many places and
/// how many of them are in a state only a command leads to in `was`, and how
/// many commands did nothing in `is` since the page is told that they don't run.
fn plays_alike(
    name: &str,
    (was, is): (&Workflow, &Workflow),
    platform: KeyPlatform,
    alike: Alike,
) -> [usize; 3] {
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
    let (mut places, mut in_alone, mut stopped) = (0, 0, 0);
    while let Some(((at_a, at_b), row)) = open.pop_front() {
        if places == alike.most {
            break;
        }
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
            let mut down = at_a.down.iter().chain(&at_b.down);
            let is_down = down.any(|down| main_key(&down.reported) == main_key(keys));
            let keys = keys.to_string();
            match is_down {
                true if alike.lost_releases => events.push((Happening::PressAnew(keys), 1)),
                true => {}
                false if at_a.down.len() < 3 => events.push((Happening::Press(keys), 1)),
                false => {}
            }
        }
        let mut releases: Vec<&String> = Vec::new();
        for down in at_a.down.iter().chain(&at_b.down) {
            if !releases.contains(&&down.reported) {
                releases.push(&down.reported);
            }
        }
        let releases = releases.into_iter().cloned();
        events.extend(releases.map(|keys| (Happening::Release(keys), 1)));
        if let Some(next) = a.evaluator.next_hold(&at_a) {
            events.push((Happening::TimePassed, next.at_ms));
        }
        for (event, now) in events {
            let of_b = b.evaluator.step(&at_b, &event, now);
            if of_b.does_nothing_at(&at_b) && b.says_it_stops(&at_b, &event) {
                stopped += 1;
                continue;
            }
            let of_a = a.evaluator.step(&at_a, &event, now);
            let mut row = row.clone();
            row.push(event);
            let (does_a, does_b) = (a.does(&of_a), b.does(&of_b));
            assert!(does_a == does_b, "{name}: {row:?}\n{does_a:?}\n{does_b:?}");
            if alike.exactly {
                let (keys_a, keys_b) = (a.keys(&of_a, platform), b.keys(&of_b, platform));
                assert!(keys_a == keys_b, "{name}: {row:?}\n{keys_a:?}\n{keys_b:?}");
            }
            let next = (still(of_a.place), still(of_b.place));
            if known.insert(next.clone()) {
                open.push_back((next, row));
            }
        }
    }
    [places, in_alone, stopped]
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
            let alike = Alike {
                exactly: true,
                lost_releases: true,
                most: usize::MAX,
            };
            let [places, in_alone, stopped] = plays_alike(&name, (&was, &is), platform, alike);
            println!("{name}: {places} places, {in_alone} where only a command leads");
            assert_eq!(stopped, 0, "{name}");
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

/// Two shortcuts on one main key share the state that waits for it. Renamed, one
/// of them is on another key: no command is led elsewhere and no state is made
/// for it. One that would end what that key holds doesn't run then, and the page
/// is told so of it; all else does the same.
#[test]
fn a_command_that_stops_once_a_key_has_another_name_is_said_to() {
    let (mut renamed, mut stops) = (0, Vec::new());
    for context in every_context() {
        let (platform, library) = (context.platform, context.library);
        for template in Template::ALL {
            let lists = of_template(template, platform, library);
            let old = &lists.workflow;
            let (was, is) = (with_states_of_their_own(old), complete(old));
            let pressed = old.exits.iter().filter(|exit| exit.on == On::Press);
            let keys: BTreeSet<&String> = pressed.filter_map(|exit| exit.keys.as_ref()).collect();
            for from in keys.into_iter().filter(|keys| *keys != OTHER_KEY) {
                let name = format!("{template:?} on {platform:?} with {library:?}, {from}");
                let to = "ctrl+shift+f7".to_string();
                let from = from.clone();
                let rename = Edit::RenameKey { from, to };
                let (checks, lists) = (context.clone(), &lists);
                let context = EditContext { checks, lists };
                let now = |workflow| apply(workflow, &rename, &context).unwrap().workflow;
                let (now_was, now_is) = (now(&was), now(&is));
                let ways = |workflow: &Workflow| -> Vec<(String, u32, u32)> {
                    let exits = workflow.exits.iter();
                    exits
                        .map(|exit| (exit.id.clone(), exit.from, exit.to))
                        .collect()
                };
                assert_eq!(ways(&now_is), ways(&is), "{name}");
                let alike = Alike {
                    exactly: false,
                    // `now_was` was made for keys that were never down together,
                    // so it doesn't say what is right there.
                    lost_releases: false,
                    most: usize::MAX,
                };
                let [_, _, stopped] = plays_alike(&name, (&now_was, &now_is), platform, alike);
                renamed += 1;
                if stopped > 0 {
                    stops.push(name);
                }
            }
        }
    }
    println!("{renamed} renamed, {stops:#?}");
    assert!(renamed > 30 && !stops.is_empty(), "{renamed}, {stops:?}");
}

/// A person's own lists, put together at random: where no state a key leads to
/// waits for any of the keys down, one is made for the command, as before.
#[test]
fn a_command_does_the_same_with_whatever_lists() {
    let mut numbers = Numbers(0x0c0d_2026_1230);
    let (mut fewer, mut left, mut all) = (0, 0, 0);
    for case in 0..60 {
        for context in every_context() {
            let (platform, library) = (context.platform, context.library);
            let base = ProfileValues::from_settings(&crate::settings::get_default_settings());
            let values = random_values(&mut numbers, &base);
            let old = from_lists(&values, 300, platform, library).workflow;
            let name = format!("case {case} on {platform:?} with {library:?}");
            let (was, is) = (with_states_of_their_own(&old), complete(&old));
            let states = |workflow| by_commands_alone(workflow).len();
            assert!(states(&is) <= states(&was), "{name}");
            fewer += usize::from(states(&is) < states(&was));
            left += usize::from(states(&is) > 0);
            all += usize::from(states(&was) > 0);
            // Those that can differ, as far as this keeps the test short.
            if states(&was) > 0 {
                let alike = Alike {
                    exactly: false,
                    lost_releases: true,
                    most: 120,
                };
                let [_, _, stopped] = plays_alike(&name, (&was, &is), platform, alike);
                assert_eq!(stopped, 0, "{name}");
            }
        }
    }
    println!("{all} of 540 had one, {fewer} have fewer, {left} still have one");
    assert!(fewer > 20 && left > 0, "{fewer} fewer, {left} left");
}
