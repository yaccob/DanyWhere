//! What is played. The dangerous places each have a group of their own,
//! written out; the rest is every short sequence, and chance with a fixed
//! beginning.

use std::sync::{Arc, OnceLock};

use super::setups::*;
use super::{told, Event, Sequence, Setup, What};
use crate::append_text::KeyPlatform;
use crate::settings::KeyboardImplementation;
use crate::workflow::tests::random_lists::Numbers;
use crate::workflow::{TOGGLE, TOGGLE_POST_PROCESS};

/// A group of sequences of one kind.
pub(super) struct Group {
    pub name: &'static str,
    pub sequences: Vec<Sequence>,
}

/// The keys of a setup, the factory's of its system or the user's: the one
/// that starts and holds, the instruction's, and the one that ends a tapped
/// recording.
fn keys_of(setup: &Setup) -> [&'static str; 3] {
    if setup.name.starts_with("the user's keys") {
        return ["ctrl+space", "tab", "return"];
    }
    match setup.platform {
        KeyPlatform::Linux => ["ctrl+alt+space", "ctrl+alt+shift+space", "ctrl+alt+space"],
        _ => ["ctrl+space", "tab", "ctrl+space"],
    }
}

pub(super) fn sequence(setup: &Arc<Setup>, name: &str, words: &str) -> Sequence {
    let [key, spoken, ends] = keys_of(setup);
    let words = words
        .replace("$key", key)
        .replace("$ends", ends)
        .replace("$spoken", spoken)
        .replace("$end", other_end(setup.platform))
        .replace("$other", other_key(setup.platform));
    Sequence {
        name: name.to_string(),
        setup: setup.clone(),
        events: told::read(&words),
        at_once: false,
    }
}

/// A tap that begins a dictation and one that ends it: what is worked on at
/// 200.
const AT_WORK: &str = "0 press $key, 60 release $key, 1000 press $ends, 1060 release $ends";

/// Which of the six computers it is.
pub(super) fn nr(platform: KeyPlatform, library: KeyboardImplementation) -> usize {
    let system = match platform {
        KeyPlatform::Macos => 0,
        KeyPlatform::Windows => 1,
        KeyPlatform::Linux => 2,
    };
    2 * system + usize::from(library != KeyboardImplementation::HandyKeys)
}

/// The dangerous places on `platform` with `library`, made once.
pub(super) fn dangerous(
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> &'static [Group] {
    static MADE: [OnceLock<Vec<Group>>; 6] = [const { OnceLock::new() }; 6];
    MADE[nr(platform, library)].get_or_init(|| each_dangerous(platform, library))
}

/// What was promised to stay as it is (the table's lines A1 to A8), and what
/// is to be tried first: the factory's keys, the user's, ⌥Space.
pub(super) fn first(platform: KeyPlatform, library: KeyboardImplementation) -> &'static [Group] {
    static MADE: [OnceLock<Vec<Group>>; 6] = [const { OnceLock::new() }; 6];
    MADE[nr(platform, library)].get_or_init(|| each_first(platform, library))
}

/// Every key the user's lists have, the same on each system.
const THE_USERS_KEYS: [&str; 8] = [
    "ctrl+space",
    "space",
    "shift+space",
    "return",
    "ctrl+return",
    "ctrl+shift+return",
    "shift+return",
    "tab",
];

fn each_first(platform: KeyPlatform, library: KeyboardImplementation) -> Vec<Group> {
    let promised = [
        ("A1 escape with the key held", "0 press $key, 500 escape, 700 press f9, 900 release $key, 1000 release f9"),
        ("A1 escape with the key held, then a dictation", "0 press $key, 500 escape, 900 release $key, 1500 press $key, 1560 release $key, 2500 press $key, 2560 release $key, 3000 finished"),
        ("A2 the cross while a new one waits", "AT, 1100 press $key, 1160 release $key, 1500 cancel, 2000 finished"),
        ("A3 escape while a new one waits", "AT, 1100 press $key, 1160 release $key, 1500 escape, 2000 finished"),
        ("A4 the start key while one is worked on", "AT, 1100 press $key, 1160 release $key, 2000 finished, 3000 press $key, 3060 release $key, 3500 finished"),
        ("A4 the start key twice while one is worked on", "AT, 1100 press $key, 1160 release $key, 1400 press $key, 1460 release $key, 2000 finished"),
        ("A5 return while a new one waits", "AT, 1100 press $key, 1160 release $key, 1500 press return, 1560 release return, 2000 finished"),
        ("A5 tab while a new one waits", "AT, 1100 press $key, 1160 release $key, 1500 press tab, 1560 release tab, 2000 finished"),
        ("A7 another app that knows the key, let go of", "0 press $key, 500 profile other end, 1000 release $key, 1500 finished"),
        ("A7 another app that doesn't know the key, held", "0 press $key, 500 profile other keys, 1000 release $key, 1500 finished"),
        ("A7 another app that doesn't know the key, let go of soon", "0 press $key, 100 profile other keys, 200 release $key, 1000 press $other, 1060 release $other, 1500 finished"),
        ("A7 another app after a tap, its end key", "0 press $key, 60 release $key, 500 profile other end, 1000 press $end, 1060 release $end, 1500 finished"),
        ("A8 a field of DanyWhere's own, a dictation key", "0 field's button, 1000 press $key, 1060 release $key, 1500 finished"),
    ];
    let played = |setup: &Arc<Setup>, more: &[(&str, &str)]| -> Vec<Sequence> {
        let each = promised.iter().chain(more);
        each.map(|(name, words)| sequence(setup, name, &words.replace("AT", AT_WORK)))
            .collect()
    };
    let of_the_users = [
        ("A6 a new start, the end key still down", "0 press ctrl+space, 60 release ctrl+space, 1000 press return, 1100 press ctrl+space, 1160 release ctrl+space, 1300 release return, 2000 finished"),
        ("A6 a new start once it is worked through, the end key still down", "0 press ctrl+space, 60 release ctrl+space, 1000 press return, 1100 finished, 1200 press ctrl+space, 1260 release ctrl+space, 1500 release return"),
        ("space held", "0 press space, 1000 release space, 1500 finished"),
        ("space typed", "0 press space, 100 release space"),
        ("return held", "0 press return, 1000 release return, 1500 finished"),
        ("ctrl+space held", "0 press ctrl+space, 1000 release ctrl+space, 1500 finished"),
        ("tapped, ended with space", "0 press ctrl+space, 60 release ctrl+space, 1000 press space, 1060 release space, 1500 finished"),
        ("tapped, ended with shift+space", "0 press ctrl+space, 60 release ctrl+space, 1000 press shift+space, 1060 release shift+space, 1500 finished"),
        ("tapped, ended with shift+return", "0 press ctrl+space, 60 release ctrl+space, 1000 press shift+return, 1060 release shift+return, 1500 finished"),
        ("tapped, tapped again", "0 press ctrl+space, 60 release ctrl+space, 1000 press ctrl+space, 1060 release ctrl+space, 1500 press return, 1560 release return, 2000 finished"),
        ("an instruction, tapped, ended with return", "0 press ctrl+space, 60 release ctrl+space, 500 press tab, 560 release tab, 1000 press return, 1060 release return, 1500 finished"),
        ("an instruction, held", "0 press ctrl+space, 60 release ctrl+space, 500 press tab, 1000 release tab, 1500 finished"),
        ("space held, an instruction, let go of", "0 press space, 500 press tab, 560 release tab, 1000 release space, 1500 finished"),
        ("11 shift+space held, shift+return", "0 press shift+space, 1000 press shift+return, 1060 release shift+return, 1500 release shift+space, 2000 finished"),
        ("11 shift+space held, shift+tab", "0 press shift+space, 1000 press shift+tab, 1060 release shift+tab, 1500 release shift+space, 2000 finished"),
        ("10 tapped, ctrl+tab", "0 press ctrl+space, 60 release ctrl+space, 1000 press ctrl+tab, 1060 release ctrl+tab, 1500 press return, 1560 release return, 2000 finished"),
        ("10 held, ctrl+tab", "0 press ctrl+space, 1000 press ctrl+tab, 1060 release ctrl+tab, 1500 release ctrl+space, 2000 finished"),
    ];
    let of_the_factory = [
        ("tap and tap", "0 press $key, 60 release $key, 1000 press $key, 1060 release $key, 1500 finished"),
        ("held", "0 press $key, 1000 release $key, 1500 finished"),
        ("an instruction, tapped", "0 press $key, 60 release $key, 500 press $spoken, 560 release $spoken, 1000 press $key, 1060 release $key, 1500 finished"),
        ("an instruction, held", "0 press $key, 60 release $key, 500 press $spoken, 1000 release $spoken, 1500 finished"),
        ("held, an instruction, let go of", "0 press $key, 500 press $spoken, 560 release $spoken, 1000 release $key, 1500 finished"),
        ("10 tapped, ctrl+tab", "0 press $key, 60 release $key, 1000 press ctrl+tab, 1060 release ctrl+tab, 1500 press $key, 1560 release $key, 2000 finished"),
        ("10 held, ctrl+tab", "0 press $key, 1000 press ctrl+tab, 1060 release ctrl+tab, 1500 release $key, 2000 finished"),
    ];
    let each = |setup: Arc<Setup>, rows: &[(&str, &str)]| -> Vec<Sequence> {
        rows.iter()
            .map(|(name, words)| sequence(&setup, name, words))
            .collect()
    };
    let mut option = each(
        option_space(platform, library),
        &[(
            "⌥Space there and back",
            "0 press alt+space, 60 release alt+space, 1000 press alt+space, 1060 release alt+space",
        )],
    );
    option.extend(each(
        starts_openly(platform, library),
        &[
            ("⌥Space starts, tapped", "0 press alt+space, 60 release alt+space, 1000 press $key, 1060 release $key, 1500 finished"),
            ("⌥Space starts, held", "0 press alt+space, 1000 release alt+space, 1500 press $key, 1560 release $key, 2000 finished"),
        ],
    ));
    option.extend(each(
        drawn_open(platform, library),
        &[
            ("a start drawn to show at a key held back, tapped", "0 press ctrl+x, 100 release ctrl+x, 1000 press ctrl+space, 1060 release ctrl+space, 1500 finished"),
            ("a start drawn to show at a key held back, held", "0 press ctrl+x, 1000 release ctrl+x, 1500 press ctrl+space, 1560 release ctrl+space, 2000 finished"),
        ],
    ));
    // Another app comes to the front while one of the user's keys is down.
    let of_the_user = users(platform, library);
    let mut elsewhere = Vec::new();
    for keys in THE_USERS_KEYS {
        for (profile, _) in PROFILES.iter().take(3) {
            for (change, held) in [(100, "short"), (500, "long")] {
                let name = format!("{keys}, {held}, {profile}, let go of");
                let (up, end) = (change + 60, change + 1_000);
                let words = format!("0 press {keys}, {change} profile {profile}, {up} release {keys}, {end} cancel, {} finished", end + 100);
                elsewhere.push(sequence(&of_the_user, &name, &words));
            }
        }
    }
    vec![
        Group {
            name: "another app while one of the user's keys is down",
            sequences: elsewhere,
        },
        Group {
            name: "the factory's keys",
            sequences: played(&as_new(platform, library), &of_the_factory),
        },
        Group {
            name: "the user's keys",
            sequences: played(&users(platform, library), &of_the_users),
        },
        Group {
            name: "a state, and starts at Option+Space",
            sequences: option,
        },
    ]
}

/// Whose keys fast hands play.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Whose {
    /// The user's, with another profile in front now and then.
    Users,
    /// The user's example: ⌥Space leads into a state, Space dictates there.
    Example,
    Factory,
}

impl Whose {
    fn setup(self, platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
        match self {
            Self::Users => users_and_factory(platform, library),
            Self::Example => option_and_space(platform, library),
            Self::Factory => as_new(platform, library),
        }
    }
}

/// Fast hands: what comes within the times a release or a press is waited
/// for, keys that overlap, and keys that bounce.
pub(super) fn fast(
    whose: Whose,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> &'static [Group] {
    static MADE: [OnceLock<Vec<Group>>; 18] = [const { OnceLock::new() }; 18];
    MADE[6 * whose as usize + nr(platform, library)].get_or_init(|| {
        let setup = whose.setup(platform, library);
        match whose {
            Whose::Users => {
                let mut groups = fast_with(&setup);
                groups.insert(1, fast_with_another_app(&setup));
                groups.insert(2, end_keys_once_more(&setup));
                groups
            }
            Whose::Example => fast_at_the_example(&setup),
            Whose::Factory => fast_with(&setup),
        }
    })
}

/// The times between two events of fast hands.
const GAPS: [u64; 6] = [5, 20, 40, 60, 100, 300];

/// `sequence` while the last dictation is worked on, 20 ms after its end.
fn behind_another(sequence: &Sequence) -> Sequence {
    let setup = &sequence.setup;
    let mut events = self::sequence(setup, "", AT_WORK).events;
    let from = events.last().map_or(0, |event| event.at + 20);
    events.extend(sequence.events.iter().map(|event| Event {
        at: from + event.at,
        what: event.what.clone(),
    }));
    let done = events.last().map_or(0, |event| event.at + 500);
    events.push(Event {
        at: done,
        what: What::Finished,
    });
    Sequence {
        name: format!("while one is worked on: {}", sequence.name),
        events,
        ..sequence.clone()
    }
}

/// Two keys, one key twice, a cancel between, and one that bounces.
fn fast_with(setup: &Arc<Setup>) -> Vec<Group> {
    let mut pairs = Vec::new();
    let mut cancelled = Vec::new();
    for gap in GAPS {
        let mut pair = |name: String, words: String| pairs.push(sequence(setup, &name, &words));
        let up = 100 + gap;
        pair(
            format!("the instruction's key {gap} ms after the start key went up"),
            format!("0 press $key, 100 release $key, {up} press $spoken, {} release $spoken, 1000 press $ends, 1060 release $ends, 1500 finished", up + 30),
        );
        for (order, first, second) in [
            ("the start key first", "$key", "$spoken"),
            ("the instruction's first", "$spoken", "$key"),
        ] {
            pair(
                format!("both down, {order} up, {gap} ms between any two"),
                format!("0 press $key, {gap} press $spoken, {} release {first}, {} release {second}, 1500 press $ends, 1560 release $ends, 2000 finished", 2 * gap, 3 * gap),
            );
            pair(
                format!("both down, the start key long, {order} up, {gap} ms between any two"),
                format!("0 press $key, 500 press $spoken, {} release {first}, {} release {second}, 1500 press $ends, 1560 release $ends, 2000 finished", 500 + gap, 500 + 2 * gap),
            );
        }
        pair(
            format!("a tap, and the end {gap} ms after it"),
            format!(
                "0 press $key, 30 release $key, {} press $ends, {} release $ends, 1500 finished",
                30 + gap,
                60 + gap
            ),
        );
        pair(
            format!("a tap {gap} ms after a held dictation"),
            format!(
                "0 press $key, 500 release $key, {} press $key, {} release $key, 1500 finished",
                500 + gap,
                530 + gap
            ),
        );
        for what in ["escape", "cancel"] {
            let mut cancel =
                |name: String, words: String| cancelled.push(sequence(setup, &name, &words));
            cancel(
                format!("{what} {gap} ms after a tap, the start key as long after it"),
                format!("0 press $key, 100 release $key, {up} {what}, {} press $key, {} release $key, 1500 press $ends, 1560 release $ends, 2000 finished", up + gap, up + gap + 30),
            );
            cancel(
                format!("{what} {gap} ms after a held dictation"),
                format!(
                    "0 press $key, 500 release $key, {} {what}, 1500 finished",
                    500 + gap
                ),
            );
            cancel(
                format!("{what} with both down, {gap} ms between any two"),
                format!("0 press $key, {gap} press $spoken, {} {what}, {} release $key, {} release $spoken", 2 * gap, 3 * gap, 4 * gap),
            );
        }
    }
    let mut bounces = Vec::new();
    for ms in [2, 5, 10] {
        let mut bounce = |name: String, words: String| bounces.push(sequence(setup, &name, &words));
        bounce(
            format!("{ms} ms at a press, held"),
            format!(
                "0 press $key, {ms} release $key, {} press $key, 1000 release $key, 1500 finished",
                2 * ms
            ),
        );
        bounce(
            format!("{ms} ms at a release, tapped"),
            format!("0 press $key, 100 release $key, {} press $key, {} release $key, 1000 press $ends, 1060 release $ends, 1500 finished", 100 + ms, 100 + 2 * ms),
        );
        bounce(
            format!("{ms} ms at a release, held"),
            format!(
                "0 press $key, 500 release $key, {} press $key, {} release $key, 1500 finished",
                500 + ms,
                500 + 2 * ms
            ),
        );
        bounce(
            format!("{ms} ms at the end key's press"),
            format!("0 press $key, 100 release $key, 1000 press $ends, {} release $ends, {} press $ends, 1100 release $ends, 1500 finished", 1000 + ms, 1000 + 2 * ms),
        );
        bounce(
            format!("{ms} ms at the end key's release"),
            format!("0 press $key, 100 release $key, 1000 press $ends, 1100 release $ends, {} press $ends, {} release $ends, 1500 finished", 1100 + ms, 1100 + 2 * ms),
        );
    }
    bounces.push(sequence(
        setup,
        "a held dictation's key is gone for 40 ms",
        "0 press $key, 1000 release $key, 1040 press $key, 2000 release $key, 2500 finished",
    ));
    if keys_of(setup)[0] == "ctrl+space" && setup.name.starts_with("the user's keys") {
        // Space alone is a key of the user's as well.
        for gap in GAPS {
            let name =
                format!("Control goes up first, and {gap} ms later the system reports Space");
            let words = format!(
                "0 press $key, {gap} press space, 700 release space, 1500 cancel, 2000 finished"
            );
            bounces.push(sequence(setup, &name, &words));
        }
    }
    let at_work = pairs.iter().map(behind_another).collect();
    vec![
        Group {
            name: "two keys right after each other, and at once",
            sequences: pairs,
        },
        Group {
            name: "the same while the last dictation is worked on",
            sequences: at_work,
        },
        Group {
            name: "a cancel between",
            sequences: cancelled,
        },
        Group {
            name: "a key that bounces",
            sequences: bounces,
        },
    ]
}

/// Another app comes to the front within a tap, a hold, or right after them.
fn fast_with_another_app(setup: &Arc<Setup>) -> Group {
    let mut sequences = Vec::new();
    let names = PROFILES.iter().take(3).chain([&FACTORY]);
    for (profile, gap) in names.flat_map(|(name, _)| GAPS.map(|gap| (*name, gap))) {
        let mut add = |name: &str, words: String| {
            let name = format!("{profile} in front, {name}, {gap} ms between");
            sequences.push(sequence(setup, &name, &words));
        };
        add(
            "within a tap",
            format!("0 press $key, {gap} profile {profile}, {} release $key, {} press $spoken, {} release $spoken, 1500 cancel, 2000 finished", 2 * gap, 3 * gap, 4 * gap),
        );
        add(
            "within a hold",
            format!(
                "0 press $key, 500 profile {profile}, {} release $key, 1500 cancel, 2000 finished",
                500 + gap
            ),
        );
        add(
            "after a hold",
            format!(
                "0 press $key, 500 release $key, {} profile {profile}, 1500 cancel, 2000 finished",
                500 + gap
            ),
        );
        add(
            "and gone again",
            format!("0 press $key, 400 profile {profile}, {} profile defaults, {} release $key, 1500 cancel, 2000 finished", 400 + gap, 400 + 2 * gap),
        );
    }
    Group {
        name: "another app comes to the front",
        sequences,
    }
}

/// The user's end keys, each pressed again right after it ended a dictation:
/// with a modifier held on, the plain key must not start one by itself.
fn end_keys_once_more(setup: &Arc<Setup>) -> Group {
    let mut sequences = Vec::new();
    for keys in ["return", "shift+return", "shift+space", "ctrl+return"] {
        for gap in GAPS {
            for finished in ["", "1061 finished, "] {
                let when = if finished.is_empty() {
                    "at work"
                } else {
                    "worked through"
                };
                let name = format!("{keys} ends, and once more {gap} ms later, {when}");
                let words = format!("0 press $key, 60 release $key, 1000 press {keys}, 1060 release {keys}, {finished}{} press {keys}, {} release {keys}, 2000 finished", 1062 + gap, 1100 + gap);
                sequences.push(sequence(setup, &name, &words));
            }
        }
    }
    Group {
        name: "an end key once more",
        sequences,
    }
}

fn fast_at_the_example(example: &Arc<Setup>) -> Vec<Group> {
    let mut switching = Vec::new();
    let mut overlapping = Vec::new();
    let mut cancelled = Vec::new();
    for gap in GAPS {
        // ⌥Space, Space, Space, ⌥Space, each let go of after 30 ms.
        let mut at = 0;
        let mut words = Vec::new();
        for keys in ["alt+space", "space", "space", "alt+space"] {
            words.push(format!("{at} press {keys}, {} release {keys}", at + 30));
            at += 30 + gap;
        }
        words.push(format!("{} finished", at + 500));
        let name = format!("{gap} ms between the taps");
        switching.push(sequence(example, &name, &words.join(", ")));
        for what in ["escape", "cancel"] {
            let name = format!("{what} {gap} ms after the start, Space as long after it");
            let words = format!("0 press alt+space, 30 release alt+space, 500 press space, 530 release space, {} {what}, {} press space, {} release space, 1500 press space, 1530 release space, 2000 finished", 530 + gap, 530 + 2 * gap, 560 + 2 * gap);
            cancelled.push(sequence(example, &name, &words));
        }
        // Option goes up first: the system may report Space, still down, as
        // pressed without it.
        let name = format!("Option goes up first, and {gap} ms later the system reports Space");
        let words = format!("0 press alt+space, {gap} press space, 700 release space, 1500 press space, 1530 release space, 2000 finished");
        overlapping.push(sequence(example, &name, &words));
        let name = format!("Option goes up first, and the system reports Space every {gap} ms");
        let again = (1..=4).map(|nr| format!("{} press space, ", nr * gap));
        let words = format!("0 press alt+space, {}{} release space, 2500 press space, 2530 release space, 3000 finished", again.collect::<String>(), 5 * gap);
        overlapping.push(sequence(example, &name, &words));
    }
    let mut bounces = Vec::new();
    for ms in [2, 5, 10] {
        let mut bounce =
            |name: String, words: String| bounces.push(sequence(example, &name, &words));
        bounce(
            format!("{ms} ms at the press of the key that switches"),
            format!("0 press alt+space, {ms} release alt+space, {} press alt+space, 100 release alt+space", 2 * ms),
        );
        bounce(
            format!("{ms} ms at the release of the key that switches"),
            format!("0 press alt+space, 100 release alt+space, {} press alt+space, {} release alt+space", 100 + ms, 100 + 2 * ms),
        );
        bounce(
            format!("{ms} ms at the start's press, and at its release"),
            format!("0 press alt+space, 100 release alt+space, 500 press space, {} release space, {} press space, 600 release space, {} press space, {} release space, 1500 press space, 1530 release space, 2000 finished", 500 + ms, 500 + 2 * ms, 600 + ms, 600 + 2 * ms),
        );
    }
    let ends = shift_space_ends(example.platform, example.library);
    let mut again = Vec::new();
    for gap in GAPS {
        for finished in ["", "1061 finished, "] {
            let when = if finished.is_empty() {
                "at work"
            } else {
                "worked through"
            };
            let name = format!("Shift+Space ends, and once more {gap} ms later, {when}");
            let words = format!("0 press alt+space, 60 release alt+space, 500 press space, 560 release space, 1000 press shift+space, 1060 release shift+space, {finished}{} press shift+space, {} release shift+space, 2000 finished", 1062 + gap, 1100 + gap);
            again.push(sequence(&ends, &name, &words));
        }
    }
    let at_work = switching.iter().map(behind_another).collect();
    vec![
        Group {
            name: "tapped fast",
            sequences: switching,
        },
        Group {
            name: "the same while the last dictation is worked on",
            sequences: at_work,
        },
        Group {
            name: "the end key once more",
            sequences: again,
        },
        Group {
            name: "the modifier goes up first",
            sequences: overlapping,
        },
        Group {
            name: "a cancel between",
            sequences: cancelled,
        },
        Group {
            name: "a key that bounces",
            sequences: bounces,
        },
    ]
}

/// `count` sequences by chance on `setup` with [`GAPS`] between their events,
/// up to three keys down at once, some begun while a dictation is worked on;
/// the user's with another app in front now and then.
pub(super) fn fast_by_chance(
    whose: Whose,
    (platform, library): (KeyPlatform, KeyboardImplementation),
    count: usize,
    seed: u64,
) -> Vec<Sequence> {
    let setup = &whose.setup(platform, library);
    let others: Vec<_> = PROFILES.iter().take(3).chain([&FACTORY]).collect();
    let kinds = if whose == Whose::Users { 16 } else { 14 };
    let mut numbers = Numbers(seed);
    let mut keys = keys_in(setup);
    keys.push("v".to_string());
    (0..count)
        .map(|nr| {
            let begins = match nr % 3 {
                0 => sequence(setup, "", AT_WORK).events,
                _ => Vec::new(),
            };
            let mut at = begins.last().map_or(0, |event| event.at + 20);
            let mut events = begins;
            let mut down: Vec<String> = Vec::new();
            for _ in 0..8 {
                let key = keys[numbers.below(keys.len())].clone();
                let what = match numbers.below(kinds) {
                    14.. => {
                        let to = others.get(numbers.below(others.len() + 1));
                        What::Profile(to.map(|(_, id)| *id))
                    }
                    0 => What::Escape,
                    1 => What::Finished,
                    2..=7 if down.len() < 3 && !shares_a_key(&down, &key) => {
                        down.push(key.clone());
                        What::Press(key)
                    }
                    _ if !down.is_empty() => What::Release(down.remove(numbers.below(down.len()))),
                    _ => continue,
                };
                events.push(Event { at, what });
                at += GAPS[numbers.below(GAPS.len())];
            }
            for key in down {
                events.push(Event {
                    at,
                    what: What::Release(key),
                });
                at += GAPS[numbers.below(GAPS.len())];
            }
            Sequence {
                name: format!("fast by chance {nr}"),
                setup: setup.clone(),
                events,
                at_once: false,
            }
        })
        .collect()
}

fn each_dangerous(platform: KeyPlatform, library: KeyboardImplementation) -> Vec<Group> {
    let new = as_new(platform, library);
    let f9 = f9_and_t(platform, library);
    let held = while_down(platform, library);
    let secret = secret(platform, library);
    let error = with_an_error(platform, library);
    let release = starts_at_release(platform, library);
    let once_held = instructs_once_held(platform, library);
    let undrawn = tap_undrawn(platform, library);
    let open = drawn_open(platform, library);
    let openly = starts_openly(platform, library);
    let runs_on = hold_runs_on(platform, library);
    let no_end = no_key_ends(platform, library);
    let never = never_shows(platform, library);
    let if_tapped = ends_if_tapped(platform, library);
    let instructs = hold_instructs(platform, library);
    let unheard = no_key_ends(platform, KeyboardImplementation::None);
    let group = |name, each: Vec<(&Arc<Setup>, &str, String)>| Group {
        name,
        sequences: each
            .into_iter()
            .map(|(setup, name, words)| sequence(setup, name, &words))
            .collect(),
    };
    let at_work = |then: &str| format!("{AT_WORK}, {then}");
    let plain = |words: &str| words.to_string();
    vec![
        group(
            "keys while the last dictation is worked on",
            vec![
                (&new, "a tap starts once it is worked through", at_work("1200 press $key, 1260 release $key, 2000 finished")),
                (&new, "two taps take the start back", at_work("1200 press $key, 1260 release $key, 1500 press $key, 1560 release $key, 2000 finished")),
                (&new, "a key held past it records until it goes up", at_work("1200 press $key, 2000 finished, 2500 release $key, 3000 finished")),
                (&new, "a key held and let go of before it", at_work("1200 press $key, 1700 release $key, 2000 finished")),
                (&new, "the instruction's key while a start waits", at_work("1200 press $key, 1260 release $key, 1500 press $spoken, 1560 release $spoken, 2000 finished")),
                (&new, "return while a start waits", at_work("1200 press $key, 1260 release $key, 1500 press return, 1560 release return, 2000 finished")),
                (&new, "escape while a start waits", at_work("1200 press $key, 1260 release $key, 1500 escape, 2000 finished")),
                (&new, "the cross while a start waits", at_work("1200 press $key, 1260 release $key, 1500 cancel, 2000 finished")),
                (&new, "the cross, then a tap", at_work("1200 cancel, 1500 press $key, 1560 release $key, 2000 finished")),
                (&new, "the cross twice", at_work("1200 cancel, 1300 cancel, 2000 finished")),
                (&new, "a tap, and the work fails", at_work("1200 press $key, 1260 release $key, 2000 failed")),
                (&new, "the work fails", at_work("2000 failed, 2500 press $key, 2560 release $key")),
                (&new, "a tap, and the microphone fails", at_work("1200 press $key, 1260 release $key, 1500 microphone fails, 2000 finished, 2100 microphone opens, 2500 press $key, 2560 release $key")),
                (&f9, "a switch into a state, and a letter", at_work("1200 press ctrl+f9, 1260 release ctrl+f9, 1500 press t, 1560 release t, 2000 finished, 2500 press t, 2560 release t, 3000 finished")),
                (&f9, "a switch there and back", at_work("1200 press ctrl+f9, 1260 release ctrl+f9, 1500 press ctrl+f9, 1560 release ctrl+f9, 2000 finished")),
                (&held, "a state only while its key is down", at_work("1200 press ctrl+f9, 1500 release ctrl+f9, 2000 finished")),
                (&held, "a start out of it waits, and its key goes up", at_work("1200 press ctrl+f9, 1300 press ctrl+f8, 1360 release ctrl+f8, 1500 release ctrl+f9, 2000 finished")),
            ],
        ),
        group(
            "two dictations one right after the other",
            vec![
                (&new, "the end key still down", plain("0 press $key, 60 release $key, 1000 press $key, 1100 finished, 1200 release $key, 1500 press $key, 1560 release $key")),
                (&new, "another start key while the end key is down", plain("0 press $key, 60 release $key, 1000 press $key, 1040 press $other, 1100 release $key, 1200 release $other, 2000 finished")),
                (&f9, "the prefix while the end key is down", plain("0 press $key, 60 release $key, 1000 press $key, 1040 press ctrl+f9, 1100 release $key, 1200 release ctrl+f9, 2000 finished")),
                (&f9, "the start key while the letter that ended is down", plain("0 press ctrl+f9, 60 release ctrl+f9, 200 press t, 260 release t, 1000 press t, 1050 press ctrl+f9, 1100 release t, 1160 release ctrl+f9, 1300 press $key, 1360 release $key, 2000 finished, 3000 press $key, 3060 release $key, 3500 finished")),
                (&new, "held, let go of, held again at once", plain("0 press $key, 1000 release $key, 1080 press $key, 1200 finished, 2000 release $key, 2500 finished")),
                (&new, "held, let go of and down again within the wait", plain("0 press $key, 1000 release $key, 1020 press $key, 2000 release $key, 2500 finished")),
                (&new, "three, each right after the other", plain("0 press $key, 500 release $key, 600 press $key, 700 finished, 1200 release $key, 1300 press $key, 1400 finished, 1900 release $key, 2000 finished")),
                (&new, "two keys within 30 ms", plain("0 press $key, 20 press $spoken, 80 release $spoken, 1000 release $key, 2000 finished")),
            ],
        ),
        group(
            "escape and the cross",
            vec![
                (&new, "hold, escape, let go", plain("0 press $key, 500 escape, 1000 release $key")),
                (&new, "hold, escape, let go, and a dictation after it", plain("0 press $key, 500 escape, 1000 release $key, 1500 press $key, 1560 release $key, 2000 press $key, 2060 release $key, 2500 finished")),
                (&new, "hold, escape, another key, let go of both", plain("0 press $key, 500 escape, 700 press f9, 900 release $key, 1000 release f9")),
                (&f9, "hold, escape, the prefix, let go of both", plain("0 press $key, 500 escape, 700 press ctrl+f9, 900 release $key, 1000 release ctrl+f9, 1500 press t, 1560 release t")),
                (&new, "hold, the cross, let go", plain("0 press $key, 500 cancel, 1000 release $key")),
                (&new, "tap, escape", plain("0 press $key, 60 release $key, 500 escape, 1000 press $key, 1060 release $key")),
                (&new, "tap, the cross", plain("0 press $key, 60 release $key, 500 cancel, 1000 press $key, 1060 release $key")),
                (&new, "escape in the instruction, its key held", plain("0 press $key, 60 release $key, 500 press $spoken, 1000 escape, 1500 release $spoken")),
                (&new, "the cross in the instruction, both keys held", plain("0 press $key, 500 press $spoken, 1000 cancel, 1200 release $spoken, 1500 release $key")),
                (&new, "escape within the wait of a release", plain("0 press $key, 500 release $key, 520 escape, 1000 finished")),
                (&new, "escape at rest", plain("0 escape, 500 press $key, 560 release $key")),
                (&new, "the cross at rest", plain("0 cancel, 500 press $key, 560 release $key")),
                (&f9, "escape in a dictation of a state", plain("0 press ctrl+f9, 60 release ctrl+f9, 200 press t, 260 release t, 1000 escape, 1500 press t, 1560 release t")),
                (&f9, "the cross in a state", plain("0 press ctrl+f9, 60 release ctrl+f9, 500 cancel, 1000 press t, 1060 release t")),
                (&held, "the cross, the state's key still down", plain("0 press ctrl+f9, 100 press ctrl+f8, 160 release ctrl+f8, 500 cancel, 1000 release ctrl+f9")),
            ],
        ),
        group(
            "another app in front",
            vec![
                (&new, "hold, the same keys there, let go", plain("0 press $key, 1000 profile other end, 1400 release $key, 2000 finished")),
                (&new, "hold, the same keys there, let go at once", plain("0 press $key, 1000 profile other end, 1200 release $key, 2000 press $end, 2060 release $end, 2500 finished")),
                (&new, "past the hold time since the press, not since the change", plain("0 press $key, 200 profile other end, 400 release $key, 1000 press $end, 1060 release $end, 2000 finished")),
                (&new, "the change right at the hold time", plain("0 press $key, 300 profile other end, 310 release $key, 1000 press $end, 1060 release $end, 2000 finished")),
                (&new, "there and back at once, past the hold time", plain("0 press $key, 1000 profile other end, 1050 profile defaults, 1100 release $key, 2000 finished")),
                (&new, "hold short, the same keys there, let go", plain("0 press $key, 100 profile other end, 200 release $key, 1000 press $end, 1060 release $end, 2000 finished")),
                (&new, "hold, no such key there, let go", plain("0 press $key, 1000 profile other keys, 1400 release $key, 2000 finished, 2500 press $other, 2560 release $other")),
                (&new, "hold short, no such key there, let go", plain("0 press $key, 100 profile other keys, 200 release $key, 1000 press $other, 1060 release $other, 2000 finished")),
                (&new, "tap, another end there", plain("0 press $key, 60 release $key, 500 profile other end, 1000 press $key, 1060 release $key, 1500 press $end, 1560 release $end, 2000 finished")),
                (&new, "tap, other keys there", plain("0 press $key, 60 release $key, 500 profile other keys, 1000 press $key, 1060 release $key, 1500 press $other, 1560 release $other, 2000 finished")),
                (&new, "there and back while held", plain("0 press $key, 500 profile other keys, 700 profile defaults, 1500 release $key, 2000 finished")),
                (&new, "there and back after a tap", plain("0 press $key, 60 release $key, 500 profile other end, 700 profile defaults, 1500 press $key, 1560 release $key, 2000 finished")),
                (&new, "in the instruction, none there", plain("0 press $key, 60 release $key, 500 press $spoken, 560 release $spoken, 1000 profile no instruction, 1500 press $key, 1560 release $key, 2000 finished")),
                (&new, "the instruction's key held, none there", plain("0 press $key, 60 release $key, 500 press $spoken, 1000 profile no instruction, 1500 release $spoken, 2000 finished")),
                (&new, "the instruction's key there means nothing", plain("0 press $key, 60 release $key, 500 profile no instruction, 1000 press $spoken, 1060 release $spoken, 1500 press $key, 1560 release $key, 2000 finished")),
                (&new, "while a start waits", at_work("1200 press $key, 1260 release $key, 1500 profile other keys, 2000 finished, 2500 press $other, 2560 release $other, 3000 finished")),
                (&new, "while a key held waits", at_work("1200 press $key, 1500 profile other keys, 2000 finished, 2500 release $key, 3000 finished")),
                (&new, "between press and release at rest", plain("0 profile other keys, 500 press $other, 1000 profile defaults, 1500 release $other, 2000 finished")),
                (&f9, "a state stays its workflow's", plain("0 press ctrl+f9, 60 release ctrl+f9, 500 profile other keys, 1000 press t, 1060 release t, 1500 profile defaults, 2000 press t, 2060 release t")),
                (&held, "a state's key goes up elsewhere", plain("0 press ctrl+f9, 500 profile other keys, 1000 release ctrl+f9, 1500 profile defaults")),
            ],
        ),
        group(
            "a secret recording",
            vec![
                (&secret, "short", plain("0 press ctrl+x, 100 release ctrl+x")),
                (&secret, "long", plain("0 press ctrl+x, 1000 release ctrl+x, 1500 finished")),
                (&secret, "just too short", plain("0 press ctrl+x, 299 release ctrl+x")),
                (&secret, "just long enough", plain("0 press ctrl+x, 300 release ctrl+x, 1500 finished")),
                (&secret, "another key in it", plain("0 press ctrl+x, 100 press v, 160 release v, 1000 release ctrl+x")),
                (&secret, "escape in it", plain("0 press ctrl+x, 100 escape, 1000 release ctrl+x")),
                (&secret, "the cross in it", plain("0 press ctrl+x, 100 cancel, 1000 release ctrl+x")),
                (&secret, "the end key in it", plain("0 press ctrl+x, 100 press f8, 160 release f8, 1000 release ctrl+x, 1500 finished")),
                (&secret, "escape once it shows", plain("0 press ctrl+x, 500 escape, 1000 release ctrl+x")),
                (&secret, "the end key once it shows", plain("0 press ctrl+x, 500 press f8, 560 release f8, 1000 release ctrl+x, 1500 finished")),
                (&secret, "a command in it", plain("0 press ctrl+x, 100 command toggle, 1000 release ctrl+x, 1500 finished")),
                (&secret, "the microphone fails, short", plain("0 microphone fails, 10 press ctrl+x, 100 release ctrl+x")),
                (&secret, "the microphone fails, long", plain("0 microphone fails, 10 press ctrl+x, 1000 release ctrl+x")),
                (&secret, "another app in it", plain("0 press ctrl+x, 100 profile other keys, 1000 release ctrl+x, 1500 finished")),
                (&secret, "short, while the last one is worked on", plain("0 press ctrl+x, 500 release ctrl+x, 1000 press ctrl+x, 1100 release ctrl+x, 2000 finished")),
                (&secret, "long, while the last one is worked on", plain("0 press ctrl+x, 500 release ctrl+x, 1000 press ctrl+x, 2000 finished, 2500 release ctrl+x, 3000 finished")),
                (&secret, "worked through before its hold time", plain("0 press ctrl+x, 500 release ctrl+x, 1000 press ctrl+x, 1100 finished, 2000 release ctrl+x, 3000 finished")),
                (&undrawn, "short, and no box for it", plain("0 press ctrl+x, 100 release ctrl+x, 1000 press ctrl+space, 1060 release ctrl+space")),
                (&open, "short, drawn to show", plain("0 press ctrl+x, 100 release ctrl+x, 1000 cancel")),
                (&open, "long, drawn to show", plain("0 press ctrl+x, 1000 release ctrl+x, 1500 finished")),
                (&openly, "a box of the page's that shows, tapped", plain("0 press alt+space, 100 release alt+space, 1000 press $key, 1060 release $key, 1500 finished")),
                (&secret, "as a key in a recording", plain("0 press ctrl+space, 60 release ctrl+space, 500 press ctrl+x, 560 release ctrl+x, 1000 press f8, 1060 release f8, 1500 finished")),
            ],
        ),
        group(
            "a workflow with an error",
            vec![
                (&error, "tap and tap", plain("0 press $key, 60 release $key, 1000 press $key, 1060 release $key, 2000 finished")),
                (&error, "hold", plain("0 press $key, 1000 release $key, 2000 finished")),
                (&error, "an instruction, tapped", plain("0 press $key, 60 release $key, 500 press $spoken, 560 release $spoken, 1000 press $key, 1060 release $key, 2000 finished")),
                (&error, "an instruction, held", plain("0 press $key, 60 release $key, 500 press $spoken, 1000 release $spoken, 2000 finished")),
                (&error, "the prefix does nothing", plain("0 press ctrl+f9, 60 release ctrl+f9, 500 press t, 560 release t")),
                (&error, "a command", plain("0 command toggle, 1000 command toggle, 2000 finished")),
            ],
        ),
        group(
            "commands from outside",
            vec![
                (&new, "toggle, toggle", plain("0 command toggle, 1000 command toggle, 2000 finished")),
                (&new, "toggle to post-process, and again", plain("0 command toggle_post_process, 1000 command toggle_post_process, 2000 finished")),
                (&new, "toggle, a key ends it", plain("0 command toggle, 1000 press $key, 1060 release $key, 2000 finished")),
                (&new, "a tap, toggle ends it", plain("0 press $key, 60 release $key, 1000 command toggle, 2000 finished")),
                (&new, "a key held, toggle ends it", plain("0 press $key, 1000 command toggle, 1500 release $key, 2000 finished")),
                (&new, "toggle in the instruction", plain("0 press $key, 60 release $key, 500 press $spoken, 560 release $spoken, 1000 command toggle, 2000 finished")),
                (&new, "toggle twice at once", plain("0 command toggle, 5 command toggle, 1000 finished")),
                (&new, "toggle while one is worked on", at_work("1200 command toggle, 2000 finished, 2500 command toggle, 3000 finished")),
                (&new, "toggle twice while one is worked on", at_work("1200 command toggle, 1500 command toggle, 2000 finished")),
                (&new, "toggle, then a tap while one is worked on", at_work("1200 command toggle, 1500 press $key, 1560 release $key, 2000 finished")),
                (&new, "a tap, then toggle while one is worked on", at_work("1200 press $key, 1260 release $key, 1500 command toggle, 2000 finished")),
                (&new, "toggle, and escape", plain("0 command toggle, 500 escape, 1000 command toggle")),
                (&new, "toggle, and the microphone fails", plain("0 microphone fails, 100 command toggle, 500 microphone opens, 1000 command toggle, 2000 command toggle, 2500 finished")),
                (&f9, "toggle in a state", plain("0 press ctrl+f9, 60 release ctrl+f9, 500 command toggle, 1000 command toggle, 1500 press t, 1560 release t")),
                (&f9, "toggle in a dictation of a state", plain("0 press ctrl+f9, 60 release ctrl+f9, 200 press t, 260 release t, 1000 command toggle, 1500 press t, 1560 release t, 2000 finished")),
            ],
        ),
        group(
            "a field of DanyWhere's own that dictates into itself",
            vec![
                (&new, "its button, twice", plain("0 field's button, 1000 field's button, 2000 finished")),
                (&new, "its button, a dictation key ends it", plain("0 field's button, 1000 press $key, 1060 release $key, 2000 finished")),
                (&new, "its button, the instruction's key", plain("0 field's button, 1000 press $spoken, 1060 release $spoken, 1500 field's button, 2000 finished")),
                (&new, "its button, escape", plain("0 field's button, 500 escape, 1000 field's button")),
                (&new, "a tap, its button ends it", plain("0 press $key, 60 release $key, 1000 field's button, 2000 finished")),
                (&new, "its button while one is worked on", at_work("1200 field's button, 2000 finished, 2500 field's button, 3000 finished")),
                (&f9, "its button in a state", plain("0 press ctrl+f9, 60 release ctrl+f9, 500 field's button, 1000 field's button, 1500 press t, 1560 release t")),
            ],
        ),
        group(
            "a cut that fails, and one that comes while the start waits",
            vec![
                (&new, "tapped, the cut fails, the end key", plain("0 cut fails, 100 press $key, 160 release $key, 500 press $spoken, 560 release $spoken, 1000 press $key, 1060 release $key, 1500 finished")),
                (&new, "held, the cut fails, let go of", plain("0 cut fails, 100 press $key, 500 press $spoken, 560 release $spoken, 1000 release $key, 1500 finished")),
                (&new, "tapped, the cut fails, its key held and let go of", plain("0 cut fails, 100 press $key, 160 release $key, 500 press $spoken, 1500 release $spoken, 2000 press $key, 2060 release $key, 2500 finished")),
                (&new, "the cut fails, then works", plain("0 cut fails, 100 press $key, 160 release $key, 500 press $spoken, 560 release $spoken, 1000 cut works, 1500 press $spoken, 1560 release $spoken, 2000 press $key, 2060 release $key, 2500 finished")),
                (&once_held, "held past its hold time", plain("0 press ctrl+f8, 1000 release ctrl+f8, 1500 press $key, 1560 release $key, 2000 finished")),
                (&once_held, "tapped", plain("0 press ctrl+f8, 60 release ctrl+f8, 1000 press $key, 1060 release $key, 1500 finished")),
                (&once_held, "held while one is worked on, past its end", at_work("1200 press ctrl+f8, 2000 finished, 3000 release ctrl+f8, 3500 press $key, 3560 release $key, 4000 finished")),
                (&once_held, "the hold time passes after the start", at_work("1200 press ctrl+f8, 1300 finished, 3000 release ctrl+f8, 3500 press $key, 3560 release $key, 4000 finished")),
                (&once_held, "held while one is worked on, and let go of before its end", at_work("1200 press ctrl+f8, 1800 release ctrl+f8, 2000 finished, 3000 press $key, 3060 release $key, 3500 finished")),
            ],
        ),
        group(
            "a recording no key ends, and Insert",
            vec![
                (&runs_on, "held, let go of, an end key", plain("0 press ctrl+x, 1000 release ctrl+x, 1500 press ctrl+space, 1560 release ctrl+space, 2000 finished")),
                (&runs_on, "tapped", plain("0 press ctrl+x, 100 release ctrl+x")),
                (&runs_on, "held while one is worked on, up before its end", plain("0 press ctrl+space, 60 release ctrl+space, 500 press ctrl+space, 560 release ctrl+space, 1000 press ctrl+x, 1500 release ctrl+x, 2000 finished, 2500 press ctrl+space, 2560 release ctrl+space, 3000 finished")),
                (&runs_on, "held while one is worked on, up after its end", plain("0 press ctrl+space, 60 release ctrl+space, 500 press ctrl+space, 560 release ctrl+space, 1000 press ctrl+x, 2000 finished, 2500 release ctrl+x, 3000 press ctrl+space, 3060 release ctrl+space, 3500 finished")),
                (&runs_on, "tapped while one is worked on", plain("0 press ctrl+space, 60 release ctrl+space, 500 press ctrl+space, 560 release ctrl+space, 1000 press ctrl+x, 1100 release ctrl+x, 2000 finished")),
                (&no_end, "held, let go of, insert", plain("0 press ctrl+x, 1000 release ctrl+x, 1500 insert, 2000 finished")),
                (&no_end, "insert, twice at once", plain("0 press ctrl+x, 1000 release ctrl+x, 1500 insert, 1520 insert too late, 2000 finished")),
                (&no_end, "insert while the key is down", plain("0 press ctrl+x, 1000 insert, 1500 release ctrl+x, 2000 finished")),
                (&no_end, "the cross, and a late click in the next recording", plain("0 press ctrl+x, 1000 release ctrl+x, 1500 cancel, 2000 press ctrl+x, 3000 release ctrl+x, 3500 insert too late, 4000 insert, 4500 finished")),
                (&no_end, "tapped", plain("0 press ctrl+x, 100 release ctrl+x")),
                (&no_end, "a command starts, and ends", plain("0 command toggle, 1000 command toggle, 1500 finished")),
                (&no_end, "another app whose keys end it, and back", plain("0 press ctrl+x, 1000 release ctrl+x, 1500 profile other keys, 2000 profile defaults, 2500 insert, 3000 finished")),
                (&no_end, "another app whose keys end it", plain("0 press ctrl+x, 1000 release ctrl+x, 1500 profile other keys, 2000 press $other, 2060 release $other, 2500 finished")),
                (&never, "held", plain("0 press ctrl+x, 1000 release ctrl+x, 1500 finished")),
                (&never, "held, and insert", plain("0 press ctrl+x, 1000 insert, 1500 release ctrl+x, 2000 finished")),
                (&never, "tapped", plain("0 press ctrl+x, 100 release ctrl+x")),
                (&if_tapped, "tapped, and tapped", plain("0 press ctrl+x, 100 release ctrl+x, 1000 press ctrl+x, 1100 release ctrl+x, 1500 finished")),
                (&if_tapped, "held", plain("0 press ctrl+x, 1000 release ctrl+x, 1500 insert, 2000 finished")),
                (&instructs, "an instruction on the hold key, held", plain("0 press ctrl+space, 60 release ctrl+space, 500 press ctrl+x, 1500 release ctrl+x, 2000 finished")),
                (&instructs, "an instruction on the hold key, down again at once", plain("0 press ctrl+space, 60 release ctrl+space, 500 press ctrl+x, 1500 release ctrl+x, 1600 press ctrl+x, 1700 release ctrl+x, 2000 finished")),
                (&unheard, "no key is heard: the command starts, and ends", plain("0 command toggle, 1000 command toggle, 1500 finished")),
            ],
        ),
        group(
            "a microphone that doesn't open, a lost release, sleep",
            vec![
                (&new, "tap, and it fails", plain("0 microphone fails, 100 press $key, 160 release $key, 500 microphone opens, 1000 press $key, 1060 release $key")),
                (&new, "hold, and it fails", plain("0 microphone fails, 100 press $key, 1000 release $key, 1200 microphone opens, 1500 press $key, 1560 release $key")),
                (&f9, "it fails in a state", plain("0 press ctrl+f9, 60 release ctrl+f9, 100 microphone fails, 500 press t, 560 release t, 1000 microphone opens, 1500 press t, 1560 release t")),
                (&new, "held, its release lost, pressed short", plain("0 press $key, 900 lose the release of $key, 1000 press $key, 1100 release $key, 2000 finished")),
                (&new, "held, its release lost, pressed long", plain("0 press $key, 900 lose the release of $key, 1000 press $key, 2000 release $key, 2500 finished")),
                (&new, "tapped, its release lost, pressed short", plain("0 press $key, 60 lose the release of $key, 200 press $key, 250 release $key, 2000 press $key, 2060 release $key, 2500 finished")),
                (&new, "the release of the end key lost", plain("0 press $key, 60 release $key, 1000 press $key, 1060 lose the release of $key, 2000 finished, 3000 press $key, 3100 release $key, 4000 press $key, 4060 release $key")),
                (&f9, "the release of the prefix lost", plain("0 press ctrl+f9, 60 lose the release of ctrl+f9, 500 press t, 560 release t, 1000 press t, 1060 release t, 1500 finished, 2000 press ctrl+f9, 2060 release ctrl+f9")),
                (&new, "sleep while a key records", plain("0 press $key, 500 away, 600 lose the release of $key, 5000 press $key, 5060 release $key, 6000 finished")),
                (&f9, "sleep in a state", plain("0 press ctrl+f9, 60 release ctrl+f9, 500 away, 5000 press t, 5060 release t")),
                (&f9, "to rest out of a state", plain("0 press ctrl+f9, 60 release ctrl+f9, 500 to rest, 1000 press t, 1060 release t")),
                (&f9, "the workflow changed in a state", plain("0 press ctrl+f9, 60 release ctrl+f9, 500 workflow changed, 1000 press t, 1060 release t")),
                (&f9, "the workflow changed in a recording", plain("0 press $key, 60 release $key, 500 workflow changed, 1000 press $key, 1060 release $key, 1500 finished")),
                (&f9, "the workflow changed while a key records", plain("0 press $key, 500 workflow changed, 1000 release $key, 1500 finished")),
                (&release, "a key that would start once it goes up, while one is worked on", at_work("1200 press ctrl+f8, 1260 release ctrl+f8, 2000 finished, 3000 press ctrl+f8, 3060 release ctrl+f8, 4000 press $key, 4060 release $key, 5000 to rest, 6000 press $key, 6060 release $key")),
                (&release, "a key that starts once it goes up", plain("0 press ctrl+f8, 500 release ctrl+f8, 1000 press $key, 1060 release $key, 1500 finished")),
            ],
        ),
    ]
}

/// The shortest sequence for each of [`super::meant::MEANT`], by its number.
pub(super) fn meant(
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Vec<(&'static str, Sequence)> {
    let new = as_new(platform, library);
    let release = starts_at_release(platform, library);
    let f8 = f8_in_the_instruction(platform, library);
    let of_linux = users(KeyPlatform::Linux, library);
    let users = users(platform, library);
    let undrawn = tap_undrawn(platform, library);
    let once_held = instructs_once_held(platform, library);
    let f9 = f9_and_t(platform, library);
    let two = two_ways_in(platform, library);
    let one = |nr: &'static str, setup: &Arc<Setup>, name: &str, words: &str| {
        (nr, sequence(setup, name, words))
    };
    vec![
        one("1", &release, "a start at a release while one is worked on", &format!("{AT_WORK}, 1200 press ctrl+f8, 1260 release ctrl+f8, 2000 finished")),
        one("3", &new, "an instruction, an app without one, its end key", "0 press $key, 60 release $key, 500 press $spoken, 560 release $spoken, 1000 profile no instruction, 1500 press $key, 1560 release $key, 2000 finished"),
        one("4", &new, "the lost release of the end key", "0 press $key, 60 release $key, 1000 press $key, 1060 lose the release of $key, 2000 finished, 3000 press $key, 3100 release $key"),
        one("5", &f8, "a key of the instruction's in a text", "0 press $key, 60 release $key, 500 press f8, 560 release f8, 1000 press $key, 1060 release $key, 1500 finished"),
        one("7", &f9, "the prefix and its letter within 30 ms", "0 press ctrl+f9, 20 press t, 80 release ctrl+f9, 200 release t, 1000 press t, 1060 release t"),
        one("8", &two, "a key without a box goes up in a state", "0 press $key, 60 release $key, 500 press ctrl+f9, 1000 press $key, 1060 release $key, 1500 finished, 2000 press ctrl+f7, 2060 release ctrl+f7, 2500 release ctrl+f9"),
        one("27", &ends_if_tapped(platform, library), "held, and let go of", "0 press ctrl+x, 1000 release ctrl+x, 2000 press ctrl+space, 2060 release ctrl+space, 2500 finished"),
        one("9", &drawn_open(platform, library), "a start drawn to show, tapped", "0 press ctrl+x, 100 release ctrl+x, 1000 press ctrl+space, 1060 release ctrl+space, 1500 finished"),
        one("11", &users, "shift+space held, shift+return", "0 press shift+space, 1000 press shift+return, 1060 release shift+return, 1500 release shift+space, 2000 finished"),
        one("15", &new, "the cross while the key is down, and another app", "0 press $key, 500 cancel, 700 profile other keys, 1000 release $key"),
        one("19", &release, "a key that starts once it goes up, and the cross", "0 press ctrl+f8, 60 release ctrl+f8, 1000 cancel, 1500 press $key, 1560 release $key, 2000 press ctrl+f8, 2060 release ctrl+f8, 2500 to rest, 3000 press $key, 3060 release $key"),
        one("20", &new, "it breaks while one is worked on, and the next is begun before that one's end", &format!("{AT_WORK}, 1200 breaks, 1500 press $key, 1560 release $key, 2000 finished, 3000 press $key, 3060 release $key, 4000 press $key, 4060 release $key")),
        one("16", &undrawn, "held on, and let go of", "0 press ctrl+x, 1000 release ctrl+x, 5000 press v, 5060 release v, 6000 press ctrl+space, 6060 release ctrl+space, 7000 finished"),
        one("18", &new, "a tap, and another 20 ms after it", "0 press $key, 30 release $key, 50 press $key, 80 release $key, 1000 cancel"),
        one("24", &option_and_space(platform, library), "the key that switches is reported again 5 ms after its release", "0 press alt+space, 100 release alt+space, 105 press alt+space, 110 release alt+space"),
        one("21", &option_and_space(platform, library), "Option goes up first, and Space is reported", "0 press alt+space, 100 press space, 700 release space, 1500 press space, 1530 release space, 2000 finished"),
        one("17", &once_held, "held past its hold time", "0 press ctrl+f8, 1000 release ctrl+f8, 1500 press $key, 1560 release $key, 2000 finished"),
        one("13", &release, "a start at a release, and its end key within 50 ms", "0 press ctrl+f8, 500 release ctrl+f8, 520 press $key, 580 release $key, 1500 finished"),
        one("31", &users, "the start key's release told right before the end key on it", "0 press ctrl+space, 200 press tab, 260 release tab, 1000 release ctrl+space, 1001 press shift+space, 1100 release shift+space, 2500 finished"),
        one("32", &users, "a start that waited, held, its key up and Tab right after", &format!("{AT_WORK}, 1200 press $key, 2000 finished, 3000 release $key, 3019 press tab, 3080 release tab, 4000 press $ends, 4060 release $ends, 5000 finished")),
        one("33", &users, "return held, and another combination on it", "0 press return, 1000 release return, 1500 finished"),
        one("34", &users, "a start key right after the release of the one that waited", "0 press return, 700 release return, 1000 press return, 1700 release return, 1715 press ctrl+space, 1760 release ctrl+space, 2200 press shift+return, 2260 release shift+return, 3000 finished, 4000 press ctrl+return, 4060 release ctrl+return, 5000 finished"),
        one("28", &waits_for_a_release(platform, library), "a key of the state behind, before the first is up", "0 press ctrl+f9, 500 press ctrl+f8, 560 release ctrl+f8, 1000 release ctrl+f9, 1500 press $key, 1560 release $key, 2000 finished"),
        one("35", &while_down(platform, library), "a start while the key is down that keeps the state", "0 press ctrl+f9, 500 press $key, 560 release $key, 1000 release ctrl+f9, 1500 press $key, 1560 release $key, 2000 finished"),
        one("29", &new, "a command ends it while the key is down, and another app", "0 press $key, 500 command toggle, 700 profile other keys, 1000 release $key, 1500 finished"),
        // Only there no key of the user's ends a recording that a service began.
        one("30", &of_linux, "begun by a service, and ended by its key", "0 service starts one, 1000 service ends it, 1500 finished"),
    ]
}

/// What the sequences by chance and the short ones are made of: the keys
/// `setup` registers at rest and in the recordings and states they lead to.
pub(super) fn keys_in(setup: &Arc<Setup>) -> Vec<String> {
    let mut app = setup.app.clone();
    let kept = app.kept();
    let mut keys: Vec<String> = Vec::new();
    for exit in &kept.made.workflow.exits {
        let Some(one) = exit.keys.as_deref().map(str::trim) else {
            continue;
        };
        if exit.on == crate::workflow::On::Command || one == crate::workflow::OTHER_KEY {
            continue;
        }
        if !keys
            .iter()
            .any(|known| crate::key_sides::identical_press(known, one))
        {
            keys.push(one.to_string());
        }
    }
    // The instruction's key comes with a held key's modifiers too.
    app.recording = true;
    app.sync();
    for binding in app.registered.values() {
        let one = &binding.current_binding;
        if !keys
            .iter()
            .any(|known| crate::key_sides::identical_press(known, one))
        {
            keys.push(one.clone());
        }
    }
    keys
}

/// `count` sequences of up to `longest` events by chance, the same on every
/// system and at every run, on `setup`: what a person can do, in any order,
/// with mishaps.
pub(super) fn by_chance(
    setup: &Arc<Setup>,
    count: usize,
    longest: usize,
    seed: u64,
) -> Vec<Sequence> {
    let mut numbers = Numbers(seed);
    let mut keys = keys_in(setup);
    keys.push("v".to_string());
    let others: Vec<&'static str> = setup
        .settings
        .profiles
        .iter()
        .filter_map(|one| PROFILES.iter().find(|(_, id)| *id == one.id))
        .map(|(_, id)| *id)
        .collect();
    (0..count)
        .map(|nr| {
            let mut events: Vec<Event> = Vec::new();
            let mut down: Vec<String> = Vec::new();
            let mut at = 0;
            let mut push = |at: u64, what: What| events.push(Event { at, what });
            for _ in 0..longest {
                at += [70, 90, 150, 320, 700][numbers.below(5)];
                let key = keys[numbers.below(keys.len())].clone();
                match numbers.below(40) {
                    0..=13 if down.len() < 3 && !shares_a_key(&down, &key) => {
                        down.push(key.clone());
                        push(at, What::Press(key));
                    }
                    0..=27 if !down.is_empty() => {
                        let key = down.remove(numbers.below(down.len()));
                        push(at, What::Release(key));
                    }
                    28..=30 => push(at, What::Finished),
                    31 => push(at, What::Failed),
                    32 => push(at, What::Command(TOGGLE)),
                    33 => push(at, What::Command(TOGGLE_POST_PROCESS)),
                    34 => push(at, What::Escape),
                    35 => push(at, What::Cancel),
                    36 | 37 if !others.is_empty() => {
                        let to = numbers.below(others.len() + 1);
                        push(at, What::Profile(others.get(to).copied()));
                    }
                    38 => {
                        push(at, What::Microphone(false));
                        push(at + 400, What::Microphone(true));
                        at += 400;
                    }
                    39 => {
                        let clicks = [What::Field, What::Insert, What::InsertLate];
                        push(at, clicks[numbers.below(clicks.len())].clone());
                    }
                    _ => {}
                }
            }
            // Every key goes up.
            for key in down {
                at += 100;
                push(at, What::Release(key));
            }
            Sequence {
                name: format!("by chance {nr}"),
                setup: setup.clone(),
                events,
                at_once: false,
            }
        })
        .collect()
}

/// Whether the main key of `key` is down already.
pub(super) fn shares_a_key(down: &[String], key: &str) -> bool {
    let main = |keys: &str| keys.rsplit('+').next().unwrap_or(keys).to_string();
    down.iter().any(|one| main(one) == main(key))
}
