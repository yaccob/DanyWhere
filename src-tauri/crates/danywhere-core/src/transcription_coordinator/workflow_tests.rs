//! Sequences of keys through today's coordinator and through the workflow
//! `workflow::from_lists` makes of the same lists: both have to come to the
//! same starts, instructions, discards, keys handed on, cancels and ends,
//! each end with its values (`today::Outcome`). The sequences are those of
//! `instruction_tests.rs`, of the reviews of the workflow (2026-12-17) and
//! some thousands made at random with a fixed seed, as the keys come from
//! the keyboard library with handy-keys on Windows and on macOS, where a
//! hold shortcut alone reaches the app in front at a short press (the
//! library's reports on it are played as handy-keys makes them,
//! `TapThroughPhase`). Every sequence a hand can make, up to a length, is
//! `workflow_proof_tests.rs`. The places where the workflow differs from
//! today on purpose are tests of their own.

use super::runner::{run_profiles, run_workflows, workflows_of};
use super::today::{Did, Key, Leave, Today};
use crate::append_text::KeyPlatform;
use crate::end_keys::EndKey;
use crate::profiles::ProfileValues;
use crate::settings::{KeyboardImplementation, PostProcessMode};
use crate::start_keys::StartKey;
use crate::workflow::{TOGGLE, TOGGLE_POST_PROCESS};

const HANDY_KEYS: KeyboardImplementation = KeyboardImplementation::HandyKeys;

fn entry(id: &str, shortcut: &str, append_text: &str, post_processes: bool) -> EndKey {
    EndKey {
        id: id.to_string(),
        shortcut: shortcut.to_string(),
        append_text: append_text.to_string(),
        post_processes,
        ..EndKey::default()
    }
}

/// ⌃Space starts and holds; ⌃⇧Space holds alone; ⌃Space, ⌃⇧Space and ⇧↩
/// end; ⇥ goes on to the instruction (and so ⌃⇥ and ⌃⇧⇥ with a hold key's
/// modifiers).
pub(super) fn values() -> ProfileValues {
    let mut values = ProfileValues::from_settings(&crate::settings::get_default_settings());
    values.post_process_mode = PostProcessMode::WithInstructionKey;
    values.start_keys = vec![StartKey {
        id: "start".to_string(),
        shortcut: "ctrl+space".to_string(),
    }];
    values.hold_keys = vec![
        entry("hold_post", "ctrl+space", "{Enter}", true),
        entry("hold_direct", "ctrl+shift+space", " ", false),
    ];
    values.end_keys = vec![
        entry("press", "ctrl+space", " ", true),
        entry("no_space", "ctrl+shift+space", "", false),
        entry("send", "shift+return", "{Shift+Enter}", true),
    ];
    values.instruction_keys = vec![entry("tab", "tab", " ", false)];
    values
}

/// On macOS: the keys of [`values`] and Space and ↩ as hold keys alone,
/// whose short press reaches the app in front, and ↩ as an end.
pub(super) fn mac_values() -> ProfileValues {
    let mut values = values();
    values
        .hold_keys
        .push(entry("hold_space", "space", " {Enter}", true));
    values
        .hold_keys
        .push(entry("hold_return", "return", "\\n\\n", true));
    values
        .end_keys
        .push(entry("return", "return", "{Enter}", true));
    values
}

/// What today's coordinator does with `keys` on `platform` with handy-keys,
/// without the differences the proof knows of (`workflow_proof_tests.rs`,
/// `KNOWN`), which it counts.
fn today_did(values: &[ProfileValues], platform: KeyPlatform, keys: &[Key]) -> Vec<Did> {
    Today::run_leaving(values, platform, HANDY_KEYS, Leave::of(0b111), keys)
}

/// What the workflows of `values` do with `keys` on `platform` with
/// handy-keys.
fn workflow_did(values: &[ProfileValues], platform: KeyPlatform, keys: &[Key]) -> Vec<Did> {
    run_workflows(
        &workflows_of(values, platform, HANDY_KEYS),
        platform,
        HANDY_KEYS,
        keys,
    )
}

use Key::{Command, Down, Switch, Up};

/// The sequences both come to the same with, on Windows and on macOS.
fn alike() -> Vec<(&'static str, Vec<Key>)> {
    let start = "ctrl+space";
    let hold = "ctrl+shift+space";
    vec![
        (
            "tapped twice",
            vec![Down(0, start), Up(100, start), Down(1000, start)],
        ),
        ("held", vec![Down(0, start), Up(800, start)]),
        (
            "a hold key alone, short",
            vec![Down(0, hold), Up(100, hold)],
        ),
        ("a hold key alone, held", vec![Down(0, hold), Up(900, hold)]),
        (
            "a tapped instruction key locks, an end sends",
            vec![
                Down(0, start),
                Up(100, start),
                Down(1000, "tab"),
                Up(1100, "tab"),
                Down(3000, "shift+return"),
            ],
        ),
        (
            "a held instruction key sends with its values",
            vec![
                Down(0, start),
                Up(100, start),
                Down(1000, "tab"),
                Up(1400, "tab"),
            ],
        ),
        (
            "in the instruction a hold key ends as the end of its combination",
            vec![
                Down(0, start),
                Up(100, start),
                Down(1000, "tab"),
                Up(1100, "tab"),
                Down(2000, hold),
                Up(2100, hold),
                Down(3000, start),
            ],
        ),
        (
            "the hold key's release after a tapped instruction key sends",
            vec![
                Down(0, hold),
                Down(500, "ctrl+shift+tab"),
                Up(600, "ctrl+shift+tab"),
                Up(900, hold),
            ],
        ),
        (
            "the hold key's release while the instruction key is down does nothing",
            vec![
                Down(0, hold),
                Down(500, "ctrl+shift+tab"),
                Up(900, hold),
                Up(1500, "ctrl+shift+tab"),
            ],
        ),
        (
            "an instruction key tapped after the hold key's release locks",
            vec![
                Down(0, hold),
                Down(700, "ctrl+shift+tab"),
                Up(800, hold),
                Up(900, "ctrl+shift+tab"),
                Down(3000, "shift+return"),
            ],
        ),
        (
            "after the hold key's release its next press is the end of its combination",
            vec![
                Down(0, hold),
                Down(500, "ctrl+shift+tab"),
                Up(600, hold),
                Up(700, "ctrl+shift+tab"),
                Down(2000, hold),
            ],
        ),
        (
            "a long held start key leaves the end to the instruction key",
            vec![
                Down(0, start),
                Down(1000, "ctrl+tab"),
                Up(1200, start),
                Up(2000, "ctrl+tab"),
            ],
        ),
        (
            "an instruction key tapped after a long held start key locks",
            vec![
                Down(0, start),
                Down(1000, "ctrl+tab"),
                Up(1100, start),
                Up(1200, "ctrl+tab"),
                Down(3000, "shift+return"),
            ],
        ),
        (
            "a hold key alone with a tapped instruction key, short: discarded",
            vec![
                Down(0, hold),
                Down(50, "ctrl+shift+tab"),
                Up(80, "ctrl+shift+tab"),
                Up(100, hold),
            ],
        ),
        (
            "review 1: the held key's release ends only its own combination",
            vec![
                Down(0, start),
                Down(50, "ctrl+tab"),
                Up(200, start),
                Up(600, "ctrl+tab"),
            ],
        ),
        (
            "review 2: the hold time belongs to the press",
            vec![
                Down(0, start),
                Down(1000, "ctrl+tab"),
                Up(1200, start),
                Up(1350, "ctrl+tab"),
            ],
        ),
        (
            "review 3: ⌃⇥ in a free recording",
            vec![
                Down(0, start),
                Up(100, start),
                Down(1000, "ctrl+tab"),
                Up(1100, "ctrl+tab"),
                Down(2000, "shift+return"),
            ],
        ),
        (
            "second review 8: a short hold with a tapped instruction runs on, as today",
            vec![
                Down(0, start),
                Down(50, "ctrl+tab"),
                Up(80, "ctrl+tab"),
                Up(100, start),
                Down(2000, "shift+return"),
            ],
        ),
        (
            "second review 10: a release that comes after the hold time is long",
            vec![Down(0, start), Up(500, start)],
        ),
        (
            "a command starts, the next one ends",
            vec![Command(0, TOGGLE), Command(1000, TOGGLE)],
        ),
        (
            "a command asking for post-processing ends a running recording",
            vec![
                Down(0, start),
                Up(100, start),
                Command(1000, TOGGLE_POST_PROCESS),
            ],
        ),
        (
            "a command ends the instruction",
            vec![
                Down(0, start),
                Up(100, start),
                Down(1000, "tab"),
                Up(1100, "tab"),
                Command(2000, TOGGLE),
            ],
        ),
    ]
}

/// The sequences of macOS's keys that reach the app in front at a short
/// press, both come to the same with.
fn alike_on_macos() -> Vec<(&'static str, Vec<Key>)> {
    vec![
        (
            "a tap goes to the app",
            vec![Down(0, "space"), Up(100, "space")],
        ),
        (
            "a hold shows and sends",
            vec![Down(0, "space"), Up(900, "space")],
        ),
        (
            "another key interrupts",
            vec![
                Down(0, "space"),
                Down(100, "x"),
                Up(150, "x"),
                Up(200, "space"),
            ],
        ),
        (
            "second review 2: another own key starts its own secret recording",
            vec![
                Down(0, "space"),
                Down(80, "return"),
                Up(120, "space"),
                Up(900, "return"),
            ],
        ),
        (
            "second review 2: another own key that is a start key starts",
            vec![
                Down(0, "return"),
                Down(80, "ctrl+space"),
                Up(120, "return"),
                Up(900, "ctrl+space"),
            ],
        ),
        (
            "second review 9: a command in the secret recording shows it and ends",
            vec![Down(0, "space"), Command(100, TOGGLE), Up(200, "space")],
        ),
        (
            "a secret recording held on to the instruction",
            vec![
                Down(0, "space"),
                Down(500, "tab"),
                Up(900, "tab"),
                Up(1000, "space"),
            ],
        ),
    ]
}

#[test]
fn today_s_coordinator_and_the_workflow_come_to_the_same() {
    let mut differ = Vec::new();
    let mut compare = |values: &[ProfileValues], platform, what: &str, keys: &[Key]| {
        let today = today_did(values, platform, keys);
        assert!(!today.is_empty(), "{what}: nothing happened today");
        let workflow = workflow_did(values, platform, keys);
        if workflow != today {
            differ.push(format!(
                "{platform:?}, {what}:\n  today    {today:?}\n  workflow {workflow:?}"
            ));
        }
    };
    for platform in [KeyPlatform::Windows, KeyPlatform::Macos] {
        for (what, keys) in alike() {
            compare(&[values()], platform, what, &keys);
        }
    }
    for (what, keys) in alike_on_macos() {
        compare(&[mac_values()], KeyPlatform::Macos, what, &keys);
    }
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}

#[test]
fn a_hold_key_that_is_the_instruction_key_ends_as_today() {
    // Second review 14: a hold key with the instruction key's combination
    // (macOS, where its short press reaches the app in front at rest). In a
    // recording its press goes on to the instruction, and a tap of it
    // already sends.
    let mut values = values();
    values.hold_keys.push(entry("hold_tab", "tab", "", true));
    let values = vec![values];
    for keys in [
        vec![
            Down(0, "ctrl+space"),
            Up(100, "ctrl+space"),
            Down(1000, "tab"),
            Up(1100, "tab"),
            Down(3000, "shift+return"),
        ],
        vec![
            Down(0, "ctrl+space"),
            Up(100, "ctrl+space"),
            Down(1000, "tab"),
            Up(1600, "tab"),
        ],
        vec![Down(0, "tab"), Up(100, "tab")],
        vec![Down(0, "tab"), Up(800, "tab")],
    ] {
        let today = today_did(&values, KeyPlatform::Macos, &keys);
        assert_eq!(
            workflow_did(&values, KeyPlatform::Macos, &keys),
            today,
            "{keys:?}"
        );
    }
}

#[test]
fn an_end_of_the_profile_switched_to_ends_as_today() {
    // Second review 4: a recording started in profile A, the application in
    // front changes to one of profile B, whose end key A doesn't have: it
    // ends with B's values.
    let a = values();
    let mut b = values();
    b.end_keys
        .push(entry("b_end", "ctrl+return", "{Enter}", false));
    b.end_keys[2].append_text = String::new();
    let values = vec![a, b];
    for platform in [KeyPlatform::Windows, KeyPlatform::Macos] {
        for keys in [
            vec![
                Down(0, "ctrl+space"),
                Up(100, "ctrl+space"),
                Switch(500, 1),
                Down(1000, "ctrl+return"),
            ],
            vec![
                Down(0, "ctrl+space"),
                Up(100, "ctrl+space"),
                Switch(500, 1),
                Down(1000, "shift+return"),
            ],
            vec![Down(0, "ctrl+space"), Switch(500, 1), Up(900, "ctrl+space")],
            vec![
                Down(0, "ctrl+space"),
                Up(100, "ctrl+space"),
                Down(1000, "tab"),
                Switch(1100, 1),
                Up(1600, "tab"),
            ],
        ] {
            let today = today_did(&values, platform, &keys);
            assert!(today.contains(&Did::Start), "{keys:?}");
            assert_eq!(
                workflow_did(&values, platform, &keys),
                today,
                "{platform:?}: {keys:?}"
            );
        }
    }
}

/// xorshift64*: the same numbers on every system and every run.
struct Numbers(u64);

impl Numbers {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// A sequence made at random from `combos`: a combination goes down only
/// while its main key is up, and up only while it is down, every key goes
/// up at the end; now and then a command. The time between two events is
/// at least 60 ms, past today's 30 ms of debouncing and 50 ms of grace
/// after a release, which are outside the workflow.
fn random_keys(numbers: &mut Numbers, combos: &[&'static str], with_commands: bool) -> Vec<Key> {
    const GAPS: [u64; 8] = [60, 90, 150, 240, 300, 360, 700, 1500];
    let main = |combo: &str| combo.rsplit('+').next().unwrap_or(combo).to_string();
    let mut keys = Vec::new();
    let mut down: Vec<&'static str> = Vec::new();
    let mut ms = 0;
    let events = 3 + numbers.below(9);
    for _ in 0..events {
        ms += GAPS[numbers.below(GAPS.len())];
        if with_commands && numbers.below(12) == 0 {
            let name = [TOGGLE, TOGGLE_POST_PROCESS][numbers.below(2)];
            keys.push(Command(ms, name));
            continue;
        }
        if !down.is_empty() && numbers.below(2) == 0 {
            let combo = down.remove(numbers.below(down.len()));
            keys.push(Up(ms, combo));
            continue;
        }
        let combo = combos[numbers.below(combos.len())];
        if down.iter().any(|held| main(held) == main(combo)) {
            continue;
        }
        down.push(combo);
        keys.push(Down(ms, combo));
    }
    while let Some(combo) = down.pop() {
        ms += GAPS[numbers.below(GAPS.len())];
        keys.push(Up(ms, combo));
    }
    keys
}

#[test]
fn today_s_coordinator_and_the_workflow_come_to_the_same_at_random() {
    let windows = [
        "ctrl+space",
        "ctrl+shift+space",
        "tab",
        "ctrl+tab",
        "ctrl+shift+tab",
        "shift+return",
        "x",
    ];
    let macos = [
        "ctrl+space",
        "ctrl+shift+space",
        "tab",
        "ctrl+tab",
        "space",
        "return",
        "shift+return",
        "x",
    ];
    let cases = [
        (KeyPlatform::Windows, vec![values()], &windows[..]),
        (KeyPlatform::Macos, vec![values()], &windows[..]),
        (KeyPlatform::Macos, vec![mac_values()], &macos[..]),
    ];
    let mut numbers = Numbers(0x2178_5eed);
    let mut compared = 0;
    for (platform, values, combos) in cases {
        for _ in 0..1500 {
            let keys = random_keys(&mut numbers, combos, true);
            let today = today_did(&values, platform, &keys);
            let workflow = workflow_did(&values, platform, &keys);
            assert_eq!(workflow, today, "{platform:?}: {keys:?}");
            compared += 1;
        }
    }
    assert_eq!(compared, 4500);
}

/// macOS's factory keys, which start and hold on ⌃Space as `hold_space`.
fn mac_factory() -> ProfileValues {
    let facts = crate::settings::SystemFacts {
        platform: Some(KeyPlatform::Macos),
        ..crate::settings::SystemFacts::default()
    };
    ProfileValues::from_settings(&crate::settings::get_default_settings_for(&facts))
}

/// What today's coordinator and the workflow come to with `keys`, the
/// profile of `values[0]` in use first, with each keyboard library on
/// macOS, as their lines.
fn both_lines(values: &[ProfileValues], keys: &[Key]) -> Vec<(String, String)> {
    [HANDY_KEYS, KeyboardImplementation::Tauri]
        .into_iter()
        .map(|library| {
            let today =
                Today::run_leaving(values, KeyPlatform::Macos, library, Leave::default(), keys);
            let workflow = run_profiles(values, KeyPlatform::Macos, library, keys);
            (
                super::workflow_proof::line(keys, &today),
                super::workflow_proof::line(keys, &workflow),
            )
        })
        .collect()
}

#[test]
fn a_held_key_ends_as_what_it_means_in_the_profile_switched_to() {
    // A239, 4: profile A is macOS's factory, whose hold shortcut
    // `hold_space` lies on ⌃Space; profile B is the user's keys, where
    // `hold_space` is Space with post-processing and " {Enter}", and ⌃Space
    // holds as `hold_ctrl_space` without. ⌃Space held, the application in
    // front changes to B, ⌃Space let go: the end is what ⌃Space means in B
    // (`end_keys::followed`), not B's end of the same id, as it was before.
    let values = vec![
        mac_factory(),
        crate::workflow::tests::users_keys::users_keys(),
    ];
    let keys = [Down(0, "ctrl+space"), Switch(150, 1), Up(600, "ctrl+space")];
    let ctrl_space_in_b = "0 down ctrl+space, 150 switch 1, 600 up ctrl+space => start, \
         end(insert text:\" \" key:Enter text-pieces:disabled context:kept)";
    for (today, workflow) in both_lines(&values, &keys) {
        assert_eq!(today, ctrl_space_in_b);
        assert_eq!(workflow, ctrl_space_in_b);
    }
}

#[test]
fn a_held_key_that_means_nothing_in_the_profile_switched_to_ends_as_the_first_hold_shortcut_there()
{
    // B has nothing on ⌃Space. Its release ends the recording all the same, and
    // what becomes of the text is B's to say: held stays held, so it ends as
    // letting go of B's first hold shortcut does (A526, A569). No recording
    // stays hanging.
    let mut b = crate::workflow::tests::users_keys::users_keys();
    b.start_keys[0].shortcut = "f5".to_string();
    b.hold_keys
        .retain(|hold| !crate::key_sides::same_press(&hold.shortcut, "ctrl+space"));
    let values = vec![mac_factory(), b];
    let keys = [Down(0, "ctrl+space"), Switch(150, 1), Up(600, "ctrl+space")];
    let comes_to = |profile: &ProfileValues, hold: &'static str| {
        let held = [Down(0, hold), Up(600, hold)];
        let alone = std::slice::from_ref(profile);
        let (platform, leave) = (KeyPlatform::Macos, Leave::default());
        let did = Today::run_leaving(alone, platform, HANDY_KEYS, leave, &held);
        let line = super::workflow_proof::line(&held, &did);
        line[line.find("end(").expect("it ends")..].to_string()
    };
    assert_eq!(values[1].hold_keys[0].shortcut, "space");
    let (in_a, in_b) = (
        comes_to(&values[0], "ctrl+space"),
        comes_to(&values[1], "space"),
    );
    assert_ne!(in_a, in_b);
    for (today, workflow) in both_lines(&values, &keys) {
        assert!(
            workflow.ends_with(&format!("=> start, {in_b}")),
            "{workflow}, not {in_b}"
        );
        assert_eq!(today, workflow);
    }
}

#[test]
fn a_held_key_that_only_starts_in_the_profile_switched_to_ends_as_the_start_shortcut_there() {
    // What the key means in B: B has only a start shortcut on
    // ⌃Space, no hold, and the release of a start shortcut means nothing.
    // The coordinator hears of the change at the key's next edge, its
    // release: held past its hold time by then, the press was a hold in A,
    // where it began, and its release ends the recording. What becomes of the
    // text is B's to say, and B has no hold shortcut, so it ends as its first
    // start shortcut does (A526, A569). Let go of before its hold time, it was
    // a tap: the recording goes on, locked, and B's start shortcut, pressed
    // again, ends it with B's end. No recording hangs.
    let mut b = mac_factory();
    b.hold_keys.clear();
    b.start_keys[0].id = "start_there".to_string();
    let values = vec![mac_factory(), b];
    let b_s_press = "=> start, end(post+earlier+context insert text:\" \" \
         text-pieces:disabled context:kept)";
    let held = [Down(0, "ctrl+space"), Switch(150, 1), Up(600, "ctrl+space")];
    for (today, workflow) in both_lines(&values, &held) {
        assert!(today.ends_with(b_s_press), "{today}");
        assert_eq!(workflow, today);
    }
    let tapped = [Down(0, "ctrl+space"), Switch(100, 1), Up(200, "ctrl+space")];
    for (today, workflow) in both_lines(&values, &tapped) {
        assert_eq!(
            today,
            "0 down ctrl+space, 100 switch 1, 200 up ctrl+space => start"
        );
        assert_eq!(workflow, today);
    }
    let pressed_again = [
        Down(0, "ctrl+space"),
        Switch(100, 1),
        Up(200, "ctrl+space"),
        Down(900, "ctrl+space"),
        Up(1000, "ctrl+space"),
    ];
    for (today, workflow) in both_lines(&values, &pressed_again) {
        assert!(today.ends_with(b_s_press), "{today}");
        assert_eq!(workflow, today);
    }
}

#[test]
fn the_app_ends_by_every_key_of_another_profile_as_the_rule_says() {
    // The rule in the tests' words (`today::in_front`) against the app's answer
    // (`app_profiles::in_the_profile_it_ends_in`): each end a key of one profile
    // makes, as it comes out with another profile in front.
    use super::today::{in_front, outcome_in};
    use crate::app_profiles::{in_the_profile_it_ends_in, DictationProfile};
    use crate::workflow::{On, Origin};
    use std::sync::Arc;
    let platform = KeyPlatform::current();
    let library = KeyboardImplementation::factory_on(platform);
    let mut no_hold = mac_factory();
    no_hold.hold_keys.clear();
    let profiles = [
        mac_factory(),
        crate::workflow::tests::users_keys::users_keys(),
        mac_hold_only(),
        mac_nothing_on_the_keys(),
        no_hold,
    ];
    let stored = crate::settings::get_default_settings();
    let (mut compared, mut differ) = (0, Vec::new());
    for (a, read) in profiles.iter().enumerate() {
        let hold_ms = stored.hold_threshold_ms;
        let kept = Arc::new(crate::workflow::make(read, hold_ms, platform, library));
        let phases = crate::workflow::phases_of(&kept.made.workflow);
        for (b, front) in profiles.iter().enumerate().filter(|(b, _)| *b != a) {
            let own = DictationProfile {
                id: "front".to_string(),
                values: front.clone(),
            };
            for exit in &kept.made.workflow.exits {
                let Some(Origin::Ends(end)) = kept.made.origins.get(&exit.id) else {
                    continue;
                };
                if !matches!(exit.on, On::Press | On::Release) {
                    continue;
                }
                let layer = "read".to_string();
                let kept = kept.clone();
                let ended = (crate::workflow::Followed { layer, kept }, exit.id.clone());
                let rule = in_front(read, front, end);
                for spoken in phases.spoken(exit.from) {
                    let ways = [None, Some(&own)];
                    let app = in_the_profile_it_ends_in(&stored, ways, end, Some(&ended), spoken);
                    let comes_to = |end| outcome_in(front, platform, "", end, spoken);
                    let (app, rule) = (comes_to(&app), comes_to(&rule));
                    compared += 1;
                    if app != rule {
                        let (on, keys) = (&exit.on, &exit.keys);
                        differ.push(format!(
                            "{a} to {b}, {on:?} {keys:?}, {end:?}, spoken {spoken}:\n  app  {app:?}\n  rule {rule:?}"
                        ));
                    }
                }
            }
        }
    }
    assert!(compared > 100, "{compared}");
    let (no, first) = (differ.len(), differ.iter().take(12).cloned());
    let first = first.collect::<Vec<_>>().join("\n");
    assert!(
        differ.is_empty(),
        "{no} of {compared}, the first ones:\n{first}"
    );
}

#[test]
fn the_workflow_s_run_inside_the_coordinator_decides_as_it_while_the_profile_changes() {
    // The run of the workflow inside the coordinator (`follow.rs`) takes
    // every key as the coordinator takes it and goes on in the other
    // profile's workflow where the application in front changes
    // (`workflow::same_state`); at each key it must have decided what the
    // coordinator did. Random sequences of a fixed seed with commands from
    // outside and changes between macOS's factory keys, the user's and
    // the factory's hold shortcut alone, without a start shortcut on its
    // combination; between two keys up to three changes, there and back.
    let values = vec![
        mac_factory(),
        crate::workflow::tests::users_keys::users_keys(),
        mac_hold_only(),
    ];
    let combos = [
        "ctrl+space",
        "ctrl+shift+space",
        "tab",
        "ctrl+tab",
        "space",
        "return",
        "shift+return",
        "x",
    ];
    let mut numbers = Numbers(0x5717_c4ed);
    let (mut compared, mut switches, mut differ) = (0, 0, Vec::new());
    for library in [HANDY_KEYS, KeyboardImplementation::Tauri] {
        for _ in 0..1500 {
            let mut keys = Vec::new();
            for key in random_keys(&mut numbers, &combos, true) {
                let at = key.at();
                keys.push(key);
                // One change of the application in front after a key, now
                // and then several before the next one (there and back).
                let mut after = 15;
                while numbers.below(4) == 0 && after < 60 {
                    keys.push(Switch(at + after, numbers.below(values.len())));
                    switches += 1;
                    after += 15;
                }
            }
            let mut today = Today::starting(
                values[0].clone(),
                KeyPlatform::Macos,
                library,
                Leave::default(),
            );
            for (index, key) in keys.iter().enumerate() {
                today.feed(*key, &values);
                if let Some(difference) = today.follow_difference() {
                    differ.push(format!("{library:?} {:?}\n  {difference}", &keys[..=index]));
                    break;
                }
                today.forget_follow_difference();
            }
            compared += 1;
        }
    }
    assert_eq!(compared, 3000);
    assert!(switches > 1000, "{switches}");
    assert!(
        differ.is_empty(),
        "{} differences, the first ones:\n{}",
        differ.len(),
        differ
            .iter()
            .take(20)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn a_key_that_holds_the_recording_ends_it_as_asked_before_it_is_let_go_of() {
    // What the overlay's pill goes by while the recording runs
    // (`PhaseBoard::end_if_let_go`): after every key and change of the
    // profile in use, the end the key that holds the recording would make
    // is the one its release then makes, now and long after.
    let values = vec![
        mac_factory(),
        crate::workflow::tests::users_keys::users_keys(),
        mac_hold_only(),
    ];
    let combos = [
        "ctrl+space",
        "ctrl+shift+space",
        "tab",
        "ctrl+tab",
        "space",
        "return",
        "ctrl+return",
        "x",
    ];
    let mut numbers = Numbers(0x89_c4ed);
    let (mut ends, mut none, mut differ) = (0, 0, Vec::new());
    for library in [HANDY_KEYS, KeyboardImplementation::Tauri] {
        for _ in 0..150 {
            let mut today = Today::starting(
                values[numbers.below(values.len())].clone(),
                KeyPlatform::Macos,
                library,
                Leave::default(),
            );
            let mut fed = Vec::new();
            for key in random_keys(&mut numbers, &combos, true) {
                let at = key.at();
                let switch = Switch(at + 15, numbers.below(values.len()));
                for key in [Some(key), (numbers.below(3) == 0).then_some(switch)]
                    .into_iter()
                    .flatten()
                {
                    today.feed(key, &values);
                    fed.push(key);
                    for later in [20, 1000] {
                        let Some((asked, made)) = today.asked_and_let_go(at + later) else {
                            continue;
                        };
                        match &made {
                            Some(_) => ends += 1,
                            None => none += 1,
                        }
                        if asked != made {
                            differ.push(format!(
                                "{library:?} {fed:?} +{later}: asked {asked:?}, made {made:?}"
                            ));
                        }
                    }
                }
            }
        }
    }
    assert!(ends > 100 && none > 100, "{ends} ends, {none} without");
    assert!(
        differ.is_empty(),
        "{} differences of {}, the first ones:\n{}",
        differ.len(),
        ends + none,
        differ
            .iter()
            .take(20)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn a_change_of_the_profile_s_keys_during_a_recording_waits_for_rest_while_the_profile_changes() {
    // As above, with the run told the layer of the keys that apply
    // (`EffectRunner::workflow_layer`) and, now and then, the keys of the
    // profile in use changed during a recording (the settings window):
    // the recording keeps the workflow it began with and its shortcuts,
    // until rest, while a change of the profile whose keys apply, also
    // where a held key keeps the keys of the profile it began in
    // (`app_profiles::HeldKey`), is followed at once (A239). At each key
    // the run must have decided what the coordinator did.
    let sets = vec![
        mac_factory(),
        crate::workflow::tests::users_keys::users_keys(),
        mac_hold_only(),
    ];
    let combos = [
        "ctrl+space",
        "ctrl+shift+space",
        "tab",
        "ctrl+tab",
        "space",
        "return",
        "shift+return",
        "x",
    ];
    let mut numbers = Numbers(0x1a7e_c0de);
    let (mut compared, mut kept_aside, mut differ) = (0, 0, Vec::new());
    for library in [HANDY_KEYS, KeyboardImplementation::Tauri] {
        for _ in 0..1000 {
            let mut values = sets.clone();
            let mut today = Today::starting(
                values[0].clone(),
                KeyPlatform::Macos,
                library,
                Leave::default(),
            );
            let mut fed = Vec::new();
            for key in random_keys(&mut numbers, &combos, true) {
                let at = key.at();
                today.feed(key, &values);
                fed.push(format!("{key:?}"));
                if let Some(difference) = today.follow_difference() {
                    differ.push(format!("{library:?} {fed:?}\n  {difference}"));
                    break;
                }
                match numbers.below(6) {
                    0 => {
                        let to = numbers.below(values.len());
                        today.feed(Switch(at + 15, to), &values);
                        fed.push(format!("Switch({}, {to})", at + 15));
                    }
                    1 => {
                        // The profile in use gets the keys of another set.
                        let here = today.in_use();
                        let to = numbers.below(sets.len());
                        values[here] = sets[to].clone();
                        if today.recording_followed() {
                            kept_aside += 1;
                        }
                        today.change_here(at + 20, values[here].clone());
                        fed.push(format!("Change({}, {here} to set {to})", at + 20));
                    }
                    _ => {}
                }
            }
            compared += 1;
        }
    }
    assert_eq!(compared, 2000);
    assert!(kept_aside > 300, "{kept_aside}");
    assert!(
        differ.is_empty(),
        "{} differences, the first ones:\n{}",
        differ.len(),
        differ
            .iter()
            .take(20)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn a_change_of_the_profile_s_keys_during_a_recording_ends_it_as_it_began() {
    // ⌃Space tapped starts a recording on macOS's factory keys; while it
    // runs, the profile in use gets the hold shortcut alone on ⌃Space,
    // where a tap of it would start nothing. The next ⌃Space still ends
    // the recording, as the keys it began with say; afterwards the new
    // keys apply. (What the end then does is read from the settings at
    // the end, as always: `dictation_snapshot::build`.)
    let values = vec![mac_factory()];
    let keys = [Down(0, "ctrl+space"), Up(100, "ctrl+space")];
    let mut changed = Today::starting(
        values[0].clone(),
        KeyPlatform::Macos,
        HANDY_KEYS,
        Leave::default(),
    );
    for key in keys {
        changed.feed(key, &values);
    }
    assert!(changed.recording_followed());
    let hold_only = mac_hold_only();
    changed.change_here(500, hold_only.clone());
    for key in [Down(900, "ctrl+space"), Up(1000, "ctrl+space")] {
        changed.feed(key, std::slice::from_ref(&hold_only));
        assert_eq!(changed.follow_difference(), None);
    }
    assert!(matches!(changed.finished()[..], [Did::Start, Did::End(_)]));
    assert!(!changed.recording_followed());
    // At rest the new keys apply: a tap of ⌃Space starts nothing to keep.
    let mut theirs = Today::starting(
        hold_only.clone(),
        KeyPlatform::Macos,
        HANDY_KEYS,
        Leave::default(),
    );
    let next = [Down(2000, "ctrl+space"), Up(2100, "ctrl+space")];
    let before = changed.finished().len();
    for key in next {
        changed.feed(key, std::slice::from_ref(&hold_only));
        theirs.feed(key, std::slice::from_ref(&hold_only));
    }
    assert_eq!(changed.finished()[before..], theirs.finished()[..]);
    assert!(!changed.recording_followed());
}

/// macOS's factory keys with the hold shortcut alone on ⌃Space: no start
/// shortcut.
fn mac_hold_only() -> ProfileValues {
    let mut values = mac_factory();
    values.start_keys.clear();
    values
}

#[test]
fn a_key_held_into_a_profile_where_it_starts_and_holds_ends_as_held_there() {
    // A recording begun in C, where ⌃Space only holds (`hold_space`), the
    // application in front changes to A, where ⌃Space starts and holds:
    // the key's release comes under A's binding of it (`start_key:start`),
    // and is still the release of the key that holds the recording. It
    // ends there as what ⌃Space held means in A (A239, 4), and nothing
    // after it hangs: a press of ⌃Space after that starts anew.
    let values = vec![mac_hold_only(), mac_factory()];
    for keys in [
        vec![Down(0, "ctrl+space"), Switch(150, 1), Up(600, "ctrl+space")],
        vec![
            Down(0, "ctrl+space"),
            Switch(150, 1),
            Up(600, "ctrl+space"),
            Down(1500, "ctrl+space"),
            Up(1600, "ctrl+space"),
        ],
        vec![
            Down(0, "ctrl+space"),
            Switch(150, 1),
            Up(600, "ctrl+space"),
            Down(1500, "ctrl+space"),
            Up(2600, "ctrl+space"),
        ],
    ] {
        for (today, workflow) in both_lines(&values, &keys) {
            assert!(today.contains("end("), "{today}");
            assert_eq!(today, workflow);
        }
    }
}

#[test]
fn a_key_held_into_a_profile_where_it_only_holds_ends_as_held_there() {
    // The other way: begun in A, where ⌃Space starts and holds, held into
    // C, where it only holds: its release, under C's binding of it, ends
    // with C's hold, not locked until a press ends it with A's tap.
    let values = vec![mac_factory(), mac_hold_only()];
    let c_s_hold = "=> start, end(insert text:\" \" text-pieces:disabled context:kept)";
    let keys = [Down(0, "ctrl+space"), Switch(150, 1), Up(600, "ctrl+space")];
    for (today, workflow) in both_lines(&values, &keys) {
        assert!(today.ends_with(c_s_hold), "{today}");
        assert_eq!(today, workflow);
    }
    // Let go of before its hold time, it was A's tap: locked, never
    // dropped as a hold shortcut's short press would be, and its next
    // press ends it.
    let tapped = [
        Down(0, "ctrl+space"),
        Switch(100, 1),
        Up(200, "ctrl+space"),
        Down(900, "ctrl+space"),
        Up(1000, "ctrl+space"),
    ];
    for (today, workflow) in both_lines(&values, &tapped) {
        assert!(today.contains("end("), "{today}");
        assert!(!today.contains("discard"), "{today}");
        assert_eq!(today, workflow);
    }
}

#[test]
fn a_key_held_while_the_profile_changes_there_and_back_ends_as_held() {
    // F, macOS's factory keys, where ⌃Space starts and holds; C, where it
    // only holds. ⌃Space held in F, the application in front changes to C
    // and back to F before the key goes up, past its hold time: the press
    // was a hold, and its release ends the recording with F's hold, as it
    // did before the run ruled and as the workflow does, never locked as a
    // tap.
    let values = vec![mac_factory(), mac_hold_only()];
    let keys = [
        Down(0, "ctrl+space"),
        Switch(150, 1),
        Switch(250, 0),
        Up(600, "ctrl+space"),
        Down(1500, "ctrl+space"),
        Up(1600, "ctrl+space"),
        Down(2500, "ctrl+space"),
        Up(3600, "ctrl+space"),
        Down(4500, "ctrl+space"),
        Up(4600, "ctrl+space"),
    ];
    let f_s_hold = "600 up ctrl+space => start, end(insert text:\" \" text-pieces:disabled \
         context:kept)";
    for (today, workflow) in both_lines(&values, &keys) {
        assert_eq!(today, workflow);
        let first = both_lines(&values, &keys[..4]);
        for (today, _) in first {
            assert!(today.ends_with(f_s_hold), "{today}");
        }
    }
}

#[test]
fn a_key_no_shortcut_has_between_two_changes_of_the_profile_is_no_edge() {
    // F, macOS's factory keys; C, the hold shortcut alone. ⌃Space held in
    // F, the application in front changes to C, F20, which no shortcut
    // has, is tapped, back to F, ⌃Space let go of past its hold time: F20
    // never reaches the coordinator, so its run hears of no change there,
    // goes from F straight back to F and ends with F's hold; the workflow
    // run alone hears of a change at the same edges, and does the same.
    let values = vec![mac_factory(), mac_hold_only()];
    let keys = [
        Down(0, "ctrl+space"),
        Switch(150, 1),
        Down(200, "f20"),
        Up(250, "f20"),
        Switch(300, 0),
        Up(600, "ctrl+space"),
    ];
    let f_s_hold = "=> start, end(insert text:\" \" text-pieces:disabled context:kept)";
    for (today, workflow) in both_lines(&values, &keys) {
        assert!(today.ends_with(f_s_hold), "{today}");
        assert_eq!(workflow, today);
    }
}

/// Where the run of the workflow inside the coordinator decided otherwise
/// than the coordinator with `keys`, the profile of `values[0]` in use
/// first, with each keyboard library on macOS: the first such step.
fn follow_differences(values: &[ProfileValues], keys: &[Key]) -> Vec<String> {
    let mut differ = Vec::new();
    for library in [HANDY_KEYS, KeyboardImplementation::Tauri] {
        let mut today = Today::starting(
            values[0].clone(),
            KeyPlatform::Macos,
            library,
            Leave::default(),
        );
        for (index, key) in keys.iter().enumerate() {
            today.feed(*key, values);
            if let Some(difference) = today.follow_difference() {
                differ.push(format!("{library:?} {:?}\n  {difference}", &keys[..=index]));
                break;
            }
        }
    }
    differ
}

#[test]
fn a_key_down_before_a_command_started_the_recording_holds_it_in_no_profile() {
    // The user's keys: ⌃Space starts a recording held, ⇧Return ends it
    // while ⌃Space is still down, a command from outside starts the next
    // one, ⇥ cuts it to an instruction, and the application in front
    // changes to macOS's factory keys. ⌃Space never held this recording:
    // its release, after ⇥'s, ends nothing in either profile, and the run
    // inside the coordinator, gone on in the factory's workflow, must not
    // take it for a hold of its own (`workflow::same_state`: the keys whose
    // release ends the recording once the others went up).
    let values = vec![
        crate::workflow::tests::users_keys::users_keys(),
        mac_factory(),
    ];
    let keys = [
        Down(0, "ctrl+space"),
        Down(90, "shift+return"),
        Command(400, TOGGLE),
        Up(700, "shift+return"),
        Down(940, "tab"),
        Switch(955, 1),
        Up(1180, "tab"),
        Up(1330, "ctrl+space"),
    ];
    let differ = follow_differences(&values, &keys);
    assert!(differ.is_empty(), "{}", differ.join("\n"));
    for (today, workflow) in both_lines(&values, &keys) {
        assert_eq!(today, workflow);
    }
}

#[test]
fn a_key_held_into_a_profile_whose_hold_has_another_key_s_id_there_ends_as_held_there() {
    // The user's keys hold on ⌃Space as `hold_ctrl_space` and on Space as
    // `hold_space`; C holds on ⌃Space as `hold_space`. ⌃Space held in the
    // user's keys, the application in front changes to C, the key goes up
    // past its hold time: the recording ends as ⌃Space held means in C,
    // C's `hold_space`, never as the user's `hold_space`, which is Space
    // (A239, 4: the key counts, not an end that has the same id there).
    let values = vec![
        crate::workflow::tests::users_keys::users_keys(),
        mac_hold_only(),
    ];
    let c_s_hold = "=> start, end(insert text:\" \" text-pieces:disabled context:kept)";
    let keys = [Down(0, "ctrl+space"), Switch(100, 1), Up(600, "ctrl+space")];
    for (today, workflow) in both_lines(&values, &keys) {
        assert!(today.ends_with(c_s_hold), "{today}");
        assert_eq!(today, workflow);
    }
}

/// `keys` with every change of the application in front that falls within
/// the grace after a key's release (`RELEASE_GRACE`, outside the workflow)
/// moved to the grace's end: the app ends the recording once the grace ran
/// out, and its dictation takes the profile of the application in front
/// then (`app_profiles::choose_at_end`, where its text goes), while the
/// workflow alone decides at the release.
fn switches_after_the_grace(keys: &[Key]) -> Vec<Key> {
    let grace = super::super::RELEASE_GRACE.as_millis() as u64;
    let mut moved = Vec::with_capacity(keys.len());
    let mut last_up = None;
    let mut late = 0;
    for key in keys {
        match *key {
            Up(at, _) => {
                last_up = Some(at);
                late = 0;
                moved.push(*key);
            }
            Switch(at, to) if last_up.is_some_and(|up| at < up + grace) => {
                let up = last_up.unwrap_or(at);
                moved.push(Switch(up + grace + late, to));
                late += 1;
            }
            _ => {
                if !matches!(key, Switch(..)) {
                    last_up = None;
                }
                moved.push(*key);
            }
        }
    }
    moved
}

#[test]
fn what_a_dictation_comes_to_while_the_profile_changes_is_the_workflow_s_alone() {
    // Where the run inside the coordinator rules, the coordinator carries
    // out what it decides, so a comparison of the two (the test above) no
    // longer sees a decision the run makes wrongly: here the app's
    // coordinator is held against the workflow run alone
    // (`workflow_runner_tests.rs`), what each sequence comes to, over the
    // sequences of the test above, a change of the application in front
    // within a release's grace moved to its end (`switches_after_the_
    // grace`). What still differs is counted and may not grow: each case
    // is a secret recording (a tap-through hold, macOS with handy-keys) or
    // keys held across each other while the profile changes, in which
    // the app ends or hands on the key and no recording is left without
    // an end.
    let values = vec![
        mac_factory(),
        crate::workflow::tests::users_keys::users_keys(),
        mac_hold_only(),
    ];
    let combos = [
        "ctrl+space",
        "ctrl+shift+space",
        "tab",
        "ctrl+tab",
        "space",
        "return",
        "shift+return",
        "x",
    ];
    let mut numbers = Numbers(0x5717_c4ed);
    let (mut compared, mut differ) = (0, Vec::new());
    for library in [HANDY_KEYS, KeyboardImplementation::Tauri] {
        for _ in 0..1500 {
            let mut keys = Vec::new();
            for key in random_keys(&mut numbers, &combos, true) {
                let at = key.at();
                keys.push(key);
                let mut after = 15;
                while numbers.below(4) == 0 && after < 60 {
                    keys.push(Switch(at + after, numbers.below(values.len())));
                    after += 15;
                }
            }
            compared += 1;
            let keys = switches_after_the_grace(&keys);
            let today = Today::run_leaving(
                &values,
                KeyPlatform::Macos,
                library,
                Leave::default(),
                &keys,
            );
            let workflow = run_profiles(&values, KeyPlatform::Macos, library, &keys);
            if today != workflow {
                differ.push(format!(
                    "{library:?}\n  app      {}\n  workflow {}",
                    super::workflow_proof::line(&keys, &today),
                    super::workflow_proof::line(&keys, &workflow)
                ));
            }
        }
    }
    assert_eq!(compared, 3000);
    assert!(
        differ.len() <= KNOWN_AT_RANDOM,
        "{} differences, {KNOWN_AT_RANDOM} known:\n{}",
        differ.len(),
        differ.join("\n")
    );
}

/// How many of the sequences above the app and the workflow alone come to
/// differently, all secret recordings or keys held across each other while
/// the profile changes.
const KNOWN_AT_RANDOM: usize = 10;

/// macOS's factory keys with nothing on ⌃Space and no instruction key: the
/// profile into which a held ⌃Space or ⇥ means nothing (A239, 4); F5
/// starts there.
fn mac_nothing_on_the_keys() -> ProfileValues {
    let mut values = mac_factory();
    values.start_keys[0].shortcut = "f5".to_string();
    values.hold_keys.clear();
    values.end_keys.retain(|end| {
        !crate::key_sides::same_press(&end.shortcut, "ctrl+space")
            && !crate::key_sides::same_press(&end.shortcut, "tab")
    });
    values.instruction_keys.clear();
    values
}

/// What the app comes to with `keys`, `values[0]` in use first: what
/// happened, and, with every key up and every hold time past, what a
/// command from outside does then (nothing where no recording runs). A
/// recording that waits for the release of a key that is up hangs.
fn to_the_end(
    values: &[ProfileValues],
    platform: KeyPlatform,
    library: KeyboardImplementation,
    keys: &[Key],
) -> Result<(Vec<Did>, Vec<Did>), String> {
    let mut today = Today::starting(values[0].clone(), platform, library, Leave::default());
    for key in keys {
        today.feed(*key, values);
    }
    let did = today.finished();
    let (running, waits) = today.left_running();
    if waits {
        return Err(format!("waits for a key that is up after {did:?}"));
    }
    if !running {
        return Ok((did, Vec::new()));
    }
    let last = keys.last().map_or(0, |key| key.at());
    today.feed(Command(last + 5_000, TOGGLE), values);
    let after = today.finished()[did.len()..].to_vec();
    Ok((did, after))
}

#[test]
fn a_key_held_into_a_profile_where_it_means_nothing_never_leaves_a_recording_hanging() {
    // A239, 4, the case without a meaning, on every system with both
    // libraries: ⌃Space (start and hold) or ⇥ (the instruction) held while
    // the application in front changes to a profile with nothing on it.
    // Held past its hold time, its release ends the recording at once,
    // with an end, so the text goes in; tapped, the recording goes on,
    // locked, waits for no key, and a command from outside ends it with an
    // end. However often the profile changes on the way, also there and
    // back, and also with the recording cut to its instruction.
    let values = vec![mac_factory(), mac_nothing_on_the_keys()];
    let held: [&[Key]; 4] = [
        &[Down(0, "ctrl+space"), Switch(150, 1), Up(600, "ctrl+space")],
        &[
            Down(0, "ctrl+space"),
            Switch(100, 1),
            Switch(200, 0),
            Switch(250, 1),
            Up(900, "ctrl+space"),
        ],
        &[
            Down(0, "ctrl+space"),
            Up(100, "ctrl+space"),
            Down(1000, "tab"),
            Switch(1150, 1),
            Up(1600, "tab"),
        ],
        &[
            Down(0, "ctrl+space"),
            Switch(150, 1),
            Down(400, "x"),
            Up(500, "x"),
            Up(1200, "ctrl+space"),
        ],
    ];
    let tapped: [&[Key]; 2] = [
        &[Down(0, "ctrl+space"), Switch(80, 1), Up(150, "ctrl+space")],
        &[
            Down(0, "ctrl+space"),
            Up(100, "ctrl+space"),
            Down(1000, "tab"),
            Switch(1050, 1),
            Up(1100, "tab"),
        ],
    ];
    let ended = |did: &[Did]| matches!(did.last(), Some(Did::End(_)));
    let mut checked = 0;
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        for library in [HANDY_KEYS, KeyboardImplementation::Tauri] {
            let at = |keys: &[Key]| format!("{platform:?} {library:?} {keys:?}");
            for keys in held {
                let (did, after) = to_the_end(&values, platform, library, keys)
                    .unwrap_or_else(|why| panic!("{}: {why}", at(keys)));
                // Linux registers no instruction key during a recording;
                // its ⇥ reaches nothing there, the recording stays locked.
                if platform == KeyPlatform::Linux
                    && keys.iter().any(|k| matches!(k, Down(_, "tab")))
                {
                    assert!(ended(&after), "{}: {did:?} {after:?}", at(keys));
                } else {
                    assert!(ended(&did), "{}: {did:?}", at(keys));
                    assert!(after.is_empty(), "{}: {after:?}", at(keys));
                }
                assert!(!did.contains(&Did::Discard), "{}: {did:?}", at(keys));
                checked += 1;
            }
            for keys in tapped {
                let (did, after) = to_the_end(&values, platform, library, keys)
                    .unwrap_or_else(|why| panic!("{}: {why}", at(keys)));
                assert!(!did.contains(&Did::Discard), "{}: {did:?}", at(keys));
                assert!(
                    ended(&did) || ended(&after),
                    "{}: {did:?} {after:?}",
                    at(keys)
                );
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 36);
}

#[test]
fn no_recording_is_left_hanging_while_the_profile_changes_at_random() {
    // The same at random, over profiles where ⌃Space starts and holds,
    // only holds, holds under another id, and means nothing: once every
    // key is up and every hold time past, no recording waits for a key's
    // release, and one that runs on, locked, ends with an end at a
    // command from outside, so no recording hangs and no text is lost.
    let values = vec![
        mac_factory(),
        mac_nothing_on_the_keys(),
        crate::workflow::tests::users_keys::users_keys(),
        mac_hold_only(),
    ];
    let combos = [
        "ctrl+space",
        "ctrl+shift+space",
        "tab",
        "ctrl+tab",
        "space",
        "return",
        "f5",
        "x",
    ];
    let mut numbers = Numbers(0x4a2b_11e5);
    let (mut checked, mut hanging) = (0, Vec::new());
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows] {
        for library in [HANDY_KEYS, KeyboardImplementation::Tauri] {
            for _ in 0..750 {
                let mut keys = Vec::new();
                for key in random_keys(&mut numbers, &combos, true) {
                    let at = key.at();
                    keys.push(key);
                    let mut after = 15;
                    while numbers.below(3) == 0 && after < 60 {
                        keys.push(Switch(at + after, numbers.below(values.len())));
                        after += 15;
                    }
                }
                checked += 1;
                match to_the_end(&values, platform, library, &keys) {
                    Err(why) => hanging.push(format!("{platform:?} {library:?} {keys:?}: {why}")),
                    Ok((_, after)) if !after.is_empty() => {
                        if !matches!(after.last(), Some(Did::End(_))) {
                            hanging.push(format!(
                                "{platform:?} {library:?} {keys:?}: a command did {after:?}"
                            ));
                        }
                    }
                    Ok(_) => {}
                }
            }
        }
    }
    assert_eq!(checked, 3000);
    assert!(
        hanging.is_empty(),
        "{} left hanging, the first ones:\n{}",
        hanging.len(),
        hanging
            .iter()
            .take(10)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn a_tapped_instruction_key_lets_the_keys_follow_the_profile_in_front() {
    // A239, 4: ⇥ tapped locks the instruction and holds the recording no
    // longer, as a tapped ⌃Space doesn't: once the application in front
    // changes to a profile without an instruction key, its keys apply,
    // so ⇥ reaches that application, and a command from outside ends the
    // recording with an end. Where a recording registers instruction keys
    // (macOS and Windows; Linux reaches the instruction only through a key
    // that holds), with both libraries.
    let values = vec![mac_factory(), mac_nothing_on_the_keys()];
    let tapped: [&[Key]; 2] = [
        &[
            Down(0, "ctrl+space"),
            Up(100, "ctrl+space"),
            Down(1000, "tab"),
            Up(1100, "tab"),
            Switch(1500, 1),
        ],
        &[
            Down(0, "ctrl+space"),
            Up(100, "ctrl+space"),
            Down(1000, "tab"),
            Switch(1050, 1),
            Up(1100, "tab"),
            Switch(1200, 0),
            Switch(1300, 1),
        ],
    ];
    let mut checked = 0;
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows] {
        for library in [HANDY_KEYS, KeyboardImplementation::Tauri] {
            for keys in tapped {
                let at = format!("{platform:?} {library:?} {keys:?}");
                let mut today =
                    Today::starting(values[0].clone(), platform, library, Leave::default());
                for key in keys {
                    today.feed(*key, &values);
                }
                assert_eq!(today.finished().last(), Some(&Did::Instruction), "{at}");
                assert!(today.keys_follow_the_profile_in_use(), "{at}");
                let (_, after) = to_the_end(&values, platform, library, keys)
                    .unwrap_or_else(|why| panic!("{at}: {why}"));
                assert!(matches!(after.last(), Some(Did::End(_))), "{at}: {after:?}");
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 8);
}

#[path = "pill_profile_tests.rs"]
mod pill_profile;
