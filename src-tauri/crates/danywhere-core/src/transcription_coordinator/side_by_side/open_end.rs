//! A recording that a key begins as it goes up
//! ([`setups::starts_at_release`]) can be ended by a key, whatever comes
//! around that release, and once its dictation is worked through a key
//! begins the next one.

use std::sync::Arc;

use super::super::workflow_proof::{LIBRARIES, SYSTEMS};
use super::super::workflow_states::{doing, edited, exit, factory, known, REST_, WORK};
use super::new::New;
use super::play::Player;
use super::setups::OTHER_KEYS;
use super::{setups, Event, Flow, Seen, Setup, Shown, What};
use crate::append_text::KeyPlatform;
use crate::profiles::{ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::KeyboardImplementation::{self, HandyKeys};
use crate::workflow::edit::{Edit, Target};
use crate::workflow::{stored, Action, On, Step, REST};

const START: &str = "ctrl+f8";

fn press(keys: &str) -> What {
    What::Press(keys.to_string())
}

fn release(keys: &str) -> What {
    What::Release(keys.to_string())
}

fn cases(end: &str) -> Vec<(&'static str, Vec<(u64, What)>)> {
    let begins = |then: Vec<(u64, What)>| {
        let mut events = vec![(0, press(START)), (60, release(START))];
        events.extend(then);
        events
    };
    vec![
        ("nothing else", begins(vec![])),
        ("cancelled", begins(vec![(1_000, What::Cancel)])),
        ("escape", begins(vec![(1_000, What::Escape)])),
        (
            "while the last one is worked on",
            vec![
                (0, press(end)),
                (60, release(end)),
                (1_000, press(end)),
                (1_060, release(end)),
                (1_200, press(START)),
                (1_260, release(START)),
                (2_000, What::Finished),
            ],
        ),
        (
            "while the last one is worked on, which fails",
            vec![
                (0, press(end)),
                (60, release(end)),
                (1_000, press(end)),
                (1_060, release(end)),
                (1_200, press(START)),
                (1_260, release(START)),
                (2_000, What::Failed),
            ],
        ),
        (
            "the microphone doesn't open",
            vec![
                (0, What::Microphone(false)),
                (100, press(START)),
                (160, release(START)),
                (1_000, What::Microphone(true)),
            ],
        ),
        (
            "another profile and back",
            begins(vec![
                (1_000, What::Profile(Some(OTHER_KEYS))),
                (2_000, What::Profile(None)),
            ]),
        ),
        (
            "another profile, which stays",
            begins(vec![(1_000, What::Profile(Some(OTHER_KEYS)))]),
        ),
    ]
}

/// Whatever was ended is worked through.
fn worked_through(player: &mut Player<New>, now: &mut u64) {
    while player.at_work > 0 {
        *now += 100;
        let what = What::Finished;
        player.event(&Event { at: *now, what });
    }
    *now += 100;
    player.until(*now);
}

fn tap(player: &mut Player<New>, now: &mut u64, keys: &str) {
    for (after, what) in [(500, press(keys)), (60, release(keys))] {
        *now += after;
        player.event(&Event { at: *now, what });
    }
    *now += 700;
    player.until(*now);
}

fn records(player: &mut Player<New>) -> bool {
    player.flow.stands().records.is_some()
}

/// What is wrong once `events` are over: a recording that runs is ended by a
/// key other than Escape, and then, as where none runs, each of `starts`
/// begins one.
fn wrong_after(setup: &Setup, events: Vec<(u64, What)>, starts: [&str; 2]) -> Vec<String> {
    let mut player = Player::new(New::begin(setup), false);
    let mut now = 1_000;
    for (at, what) in events {
        player.event(&Event { at, what });
        now = at + 1_000;
    }
    player.until(now);
    worked_through(&mut player, &mut now);
    let mut rests = vec![(player.clone(), now)];
    if records(&mut player) {
        rests.clear();
        for keys in player.flow.stands().keys {
            let (mut player, mut now) = (player.clone(), now);
            tap(&mut player, &mut now, &keys);
            if keys != "escape" && !records(&mut player) {
                worked_through(&mut player, &mut now);
                rests.push((player, now));
            }
        }
    }
    let mut wrong = Vec::new();
    if rests.is_empty() {
        wrong.push("no key ends the recording".to_string());
    }
    for (player, now) in rests {
        for keys in starts {
            let (mut player, mut now) = (player.clone(), now);
            tap(&mut player, &mut now, keys);
            if !records(&mut player) {
                wrong.push(format!("{keys} begins nothing"));
            }
        }
    }
    wrong
}

#[test]
fn a_recording_begun_at_a_release_ends_by_a_key_and_the_next_one_begins() {
    let mut wrong = Vec::new();
    for platform in SYSTEMS {
        let setup = setups::starts_at_release(platform, HandyKeys);
        let start = known(&setup.settings, platform).key;
        for (what, events) in cases(&start) {
            // With that profile's keys in front, one of them ends it and
            // neither of the defaults' starts.
            let stays = what == "another profile, which stays";
            let other = setups::other_key(platform);
            let starts: [&str; 2] = if stays { [other; 2] } else { [&start, START] };
            let found = wrong_after(&setup, events, starts);
            wrong.extend(
                found
                    .iter()
                    .map(|one| format!("{what}, {}: {one}", setup.name)),
            );
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The key goes up while another profile's keys apply: nothing begins there,
/// and back in front the workflow is as if that recording had been cancelled.
#[test]
fn a_release_that_would_begin_one_while_another_profile_applies_leaves_no_key_dead() {
    let mut wrong = Vec::new();
    for platform in SYSTEMS {
        let setup = setups::starts_at_release(platform, HandyKeys);
        let start = known(&setup.settings, platform).key;
        let events = vec![
            (0, press(START)),
            (500, What::Profile(Some(OTHER_KEYS))),
            (1_000, release(START)),
            (1_500, What::Profile(None)),
        ];
        let found = wrong_after(&setup, events, [&start, START]);
        wrong.extend(found.iter().map(|one| format!("{}: {one}", setup.name)));
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Another profile comes to the front in the middle of a dictation, begun
/// with a tap or with a key held down: a key ends it, and its text goes in.
#[test]
fn another_profile_in_the_middle_of_a_dictation_loses_no_text() {
    let mut wrong = Vec::new();
    for platform in SYSTEMS {
        let setup = setups::as_new(platform, HandyKeys);
        let start = known(&setup.settings, platform).key;
        for (name, profile) in setups::PROFILES.into_iter().take(3) {
            for (how, up) in [("tapped", 60), ("held", 2_500)] {
                let mut events = vec![
                    (0, press(&start)),
                    (up, release(&start)),
                    (1_000, What::Profile(Some(profile))),
                ];
                events.sort_by_key(|(at, _)| *at);
                let mut player = Player::new(New::begin(&setup), false);
                for (at, what) in events {
                    player.event(&Event { at, what });
                }
                player.until(3_500);
                let what = format!("{name}, {how}, {}", setup.name);
                let texts = |player: &Player<New>| {
                    let seen = player.moments.iter().flat_map(|moment| &moment.seen);
                    seen.filter(|one| matches!(one, Seen::Ends(_))).count()
                };
                // One held down ended as it went up.
                let mut comes = !records(&mut player) && texts(&player) == 1;
                for keys in player.flow.stands().keys {
                    let (mut player, mut now) = (player.clone(), 3_500);
                    tap(&mut player, &mut now, &keys);
                    comes |= !records(&mut player) && texts(&player) == 1;
                }
                if !comes {
                    wrong.push(what);
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// How the profile that comes to the front is made: the first of two keys
/// ([`hold_keys`]) holds the dictation before, the second one the next.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Next {
    /// By the defaults' workflow, in which both keys hold a dictation.
    Same,
    /// By a workflow of its own, in which the first key begins nothing.
    Own,
    /// By one in which that one holds a dictation too.
    KnowsBoth,
    /// By the lists of its keys, without the first one.
    ByLists,
    /// The same, and so are the defaults, without the second one.
    BothByLists,
}

/// The two keys: where a key can be held back, one a person types with.
fn hold_keys(platform: KeyPlatform, library: KeyboardImplementation) -> [&'static str; 2] {
    match (platform, library) {
        (KeyPlatform::Macos, HandyKeys) => ["f9", "space"],
        _ => ["ctrl+f9", "ctrl+f3"],
    }
}

/// Drawn on the page: `keys` hold a dictation that shows after their hold
/// time, in the new states `first` and the one after it.
fn holds(keys: &str, first: u32, ends: &[Step]) -> Vec<Edit> {
    let (hidden, shown) = (Target::New(first), Target::New(first + 1));
    let goes_up = |from: Target, steps: Vec<Step>| Edit::AddExit {
        from,
        on: On::Release,
        keys: Some(keys.to_string()),
        ms: None,
        to: REST_,
        steps,
        like: None,
    };
    let drops = vec![
        Step::of(Action::DiscardRecording),
        Step::with_key(Action::PassKey, keys),
    ];
    vec![
        doing(exit(REST_, On::Press, keys, hidden), &[Action::StartSecret]),
        doing(
            exit(hidden, On::Time, keys, shown),
            &[Action::RevealRecording],
        ),
        goes_up(hidden, drops),
        goes_up(shown, ends.to_vec()),
    ]
}

/// The defaults hold with the first key, with both where the two have one
/// workflow, and the profile [`WORK`] as `next` says.
fn two_that_hold(
    platform: KeyPlatform,
    library: KeyboardImplementation,
    [first, second]: [&str; 2],
    next: Next,
) -> Arc<Setup> {
    let mut settings = factory(platform, library);
    let ends = known(&settings, platform).end.steps;
    let holds_alone = |values: &mut ProfileValues, keys: &str| {
        values.start_keys.clear();
        values.end_keys.clear();
        values.instruction_keys.clear();
        values.hold_keys.truncate(1);
        values.hold_keys[0].shortcut = keys.to_string();
        values.workflow = None;
    };
    if matches!(next, Next::ByLists | Next::BothByLists) {
        let mut profiles = settings.profiles.iter_mut();
        let values = &mut profiles.find(|one| one.id == WORK).unwrap().values;
        holds_alone(values, second);
        stored::settle(&mut settings, platform, None);
    } else if next != Next::Same {
        // It follows the defaults' workflow until then.
        let drawn = super::super::workflow_states::exits(&settings, platform);
        let starts = drawn.into_iter().filter(|exit| exit.from == REST);
        let mut edits: Vec<Edit> = starts
            .map(|exit| Edit::RemoveExit { exit: exit.id })
            .collect();
        edits.extend(holds(second, 0, &ends));
        if next == Next::KnowsBoth {
            edits.extend(holds(first, 2, &ends));
        }
        settings = edited(&settings, WORK, edits, platform);
    }
    if next == Next::BothByLists {
        let mut values = ProfileValues::from_settings(&settings);
        holds_alone(&mut values, first);
        values.apply_to(&mut settings);
        settings.default_values = Some(values);
        stored::settle(&mut settings, platform, None);
        return setups::setup(format!("{next:?}"), platform, library, settings);
    }
    let mut edits = holds(first, 0, &ends);
    if next == Next::Same {
        edits.extend(holds(second, 2, &ends));
    }
    let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
    setups::setup(format!("{next:?}"), platform, library, settings)
}

/// What is wrong with the dictation `keys` hold from `pressed` on for 3 s,
/// after `events`: it begins as they go down, shows by their hold time, runs
/// as long as they are down and ends as they go up.
fn wrong_with_the_next(
    setup: &Setup,
    events: &[(u64, What)],
    keys: &str,
    pressed: u64,
) -> Option<String> {
    let mut player = Player::new(New::begin(setup), true);
    for (at, what) in events.iter().cloned() {
        player.event(&Event { at, what });
    }
    player.until(pressed);
    let before = player.moments.len();
    if records(&mut player) {
        return Some("the one before still runs".to_string());
    }
    // How many began and how many ended since.
    let came = |player: &Player<New>| {
        let new = player.moments[before..].iter();
        let seen: Vec<&Seen> = new.flat_map(|moment| &moment.seen).collect();
        let begins = seen.iter().filter(|one| matches!(one, Seen::Begins(_)));
        let ends = seen.iter().filter(|one| matches!(one, Seen::Ends(_)));
        [begins.count(), ends.count()]
    };
    let up = pressed + 3_000;
    player.event(&Event {
        at: pressed,
        what: press(keys),
    });
    player.until(pressed + 1_000);
    let shows = player.flow.stands().shown == Shown::Records;
    // The first thing noted since is of the press itself.
    let at_once = player.moments[before..]
        .iter()
        .find(|moment| !moment.later)
        .is_some_and(|moment| matches!(moment.seen[..], [Seen::Begins(_), ..]));
    player.until(up);
    let while_down = came(&player);
    player.event(&Event {
        at: up,
        what: release(keys),
    });
    player.until(up + 1_000);
    let went = (at_once, shows, while_down, came(&player));
    let is_over = !records(&mut player);
    (went != (true, true, [1, 0], [1, 1]) || !is_over).then(|| format!("{went:?}, over {is_over}"))
}

/// Another profile comes to the front in the middle of a dictation a key
/// holds: that ends as its key goes up, and the next one, held with another
/// key of that profile, begins as that goes down and ends as it goes up. So
/// it does where the profile came at rest.
#[test]
fn the_dictation_held_after_another_profile_came_to_the_front_begins_at_its_press() {
    let mut wrong = Vec::new();
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let [first, second] = hold_keys(platform, library);
            for next in [Next::Own, Next::KnowsBoth, Next::ByLists] {
                let setup = two_that_hold(platform, library, [first, second], next);
                let comes = What::Profile(Some(WORK));
                let held = |comes_at: u64| {
                    vec![
                        (0, press(first)),
                        (comes_at, comes.clone()),
                        (2_000, release(first)),
                    ]
                };
                for (when, events, over) in [
                    ("held", held(1_000), 2_000),
                    ("before its hold time", held(100), 2_000),
                    ("at rest", vec![(0, comes.clone())], 0),
                ] {
                    for gap in [70, 1_200] {
                        let found = wrong_with_the_next(&setup, &events, second, over + gap);
                        let name = &setup.name;
                        wrong.extend(found.map(|one| format!("{name}, {when}, {gap} ms: {one}")));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// No other profile comes to the front.
const ALONE: Option<&str> = None;

/// What was to be seen since moment `from`, in words; the end whose text goes
/// in is one.
fn seen_since(player: &Player<New>, from: usize) -> String {
    let seen = player.moments[from..]
        .iter()
        .flat_map(|moment| &moment.seen);
    let words = seen.map(|one| match one {
        Seen::Begins(_) => "begins".to_string(),
        Seen::Shows => "shows".to_string(),
        Seen::Ends(outcome) if outcome.insert => "text".to_string(),
        Seen::ToApp(keys) => format!("to the app: {keys}"),
        other => format!("{other:?}"),
    });
    words.collect::<Vec<_>>().join(", ")
}

/// Plays `events` one by one: what was to be seen after each, and whether
/// something records by the next.
fn told(setup: &Setup, events: &[(u64, What)]) -> Vec<(String, bool)> {
    let mut player = Player::new(New::begin(setup), true);
    let mut ends = events.iter().skip(1).map(|(at, _)| *at);
    let mut told = Vec::new();
    for (at, what) in events.iter().cloned() {
        let from = player.moments.len();
        player.event(&Event { at, what });
        player.until(ends.next().unwrap_or(at + 1_000));
        told.push((seen_since(&player, from), records(&mut player)));
    }
    told
}

/// The start key of the profile in front goes down and stays down while a key
/// still holds a dictation of the profile before: it begins none, neither then
/// nor once that key is up, and its next press does. The first dictation runs
/// on and brings its text as its key goes up. The second key reaches the app in
/// front where that profile has no transition for the first one, whose keys stay
/// until it is up, or where it is one a person types with; where the workflow
/// has both, also without another profile, the press is taken and does nothing.
#[test]
fn a_start_key_pressed_while_another_profile_s_dictation_is_held_begins_none() {
    let mut wrong = Vec::new();
    let mut played = 0;
    for platform in SYSTEMS {
        for library in LIBRARIES {
            // Without a modifier, and as one a person types with, a key starts
            // a dictation only where it can be held back.
            let pairs = match (platform, library) {
                (KeyPlatform::Macos, HandyKeys) => vec![["f9", "f12"], ["f9", "space"]],
                _ => vec![["ctrl+f9", "ctrl+f12"]],
            };
            for keys in pairs {
                let [first, second] = keys;
                // What nobody holds back shows from the first moment on.
                let begins = match hold_keys(platform, library).contains(&"space") {
                    true => "begins, shows",
                    false => "begins",
                };
                for (next, front) in [
                    (Next::Own, Some(WORK)),
                    (Next::ByLists, Some(WORK)),
                    (Next::BothByLists, Some(WORK)),
                    (Next::KnowsBoth, Some(WORK)),
                    (Next::Same, Some(WORK)),
                    (Next::Same, ALONE),
                ] {
                    let setup = two_that_hold(platform, library, keys, next);
                    let kept = matches!(next, Next::Own | Next::ByLists | Next::BothByLists);
                    let reaches = if kept || second == "space" {
                        format!("to the app: {second}")
                    } else {
                        String::new()
                    };
                    for (order, then) in [
                        ("the first one up first", [(first, 2_300), (second, 5_000)]),
                        ("the second one up first", [(second, 3_000), (first, 5_000)]),
                    ] {
                        let mut events = vec![
                            (0, press(first)),
                            (1_000, What::Profile(front)),
                            (2_000, press(second)),
                        ];
                        events.extend(then.map(|(keys, at)| (at, release(keys))));
                        events.extend([(7_000, press(second)), (9_000, release(second))]);
                        let first_ends = then[0].0 == first;
                        let up = |is_first: bool| match is_first {
                            true => ("text".to_string(), false),
                            // The first recording runs on where it is held.
                            false => (String::new(), !first_ends),
                        };
                        let expected = vec![
                            (begins.to_string(), true),
                            (String::new(), true),
                            (reaches.clone(), true),
                            up(first_ends),
                            up(!first_ends),
                            (begins.to_string(), true),
                            ("text".to_string(), false),
                        ];
                        let found = told(&setup, &events);
                        played += 1;
                        if found != expected {
                            let name = format!("{second}, {front:?}, {}, {order}", setup.name);
                            wrong.push(format!("{name}: {found:?}"));
                        }
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} of {played}: {wrong:#?}", wrong.len());
}
