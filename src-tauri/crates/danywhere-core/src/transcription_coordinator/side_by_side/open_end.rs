//! A recording that a key begins as it goes up
//! ([`setups::starts_at_release`]) can be ended by a key, whatever comes
//! around that release, and once its dictation is worked through a key
//! begins the next one.

use super::super::workflow_proof::SYSTEMS;
use super::super::workflow_states::known;
use super::new::New;
use super::play::Player;
use super::setups::OTHER_KEYS;
use super::{setups, Event, Flow, Seen, Setup, What};
use crate::settings::KeyboardImplementation::HandyKeys;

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
#[ignore = "the workflow waits on for that release, and no key does anything until it is led back to rest"]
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
