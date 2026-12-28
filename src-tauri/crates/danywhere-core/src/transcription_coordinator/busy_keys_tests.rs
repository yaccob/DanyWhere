//! Keys that go up or down while a dictation is processed: the run of the
//! workflow beside the coordinator ([`super::follow`]) has to know which
//! keys are down once the coordinator is idle again, so that the next
//! press of a key that went up meanwhile starts what it starts, and a
//! repeat of a key that stayed down starts nothing. On every system and
//! with both keyboard libraries, since the coordinator is the same; and the
//! same keys with the run by the rules deciding, in the complete workflow.

use super::today::{Did, Key, Leave, Today, HOLD_MS};
use super::workflow_states::Desk;
use super::workflow_taken_down::settled;
use crate::append_text::KeyPlatform;
use crate::profiles::ProfileValues;
use crate::settings::KeyboardImplementation;
use crate::workflow::complete::testing::switched_on;
use crate::workflow::TOGGLE;

use Key::{Command, Down, Up};

const START: &str = "ctrl+space";
const HOLD: &str = "ctrl+shift+space";
const END: &str = "shift+return";
const INSTRUCTION: &str = "tab";

/// One step of a sequence: a key, the dictation processed is done, or a
/// cancel from anywhere (the tray's).
#[derive(Debug, Clone, Copy)]
enum Busy {
    Key(Key),
    Done(u64),
    Cancel(u64),
}

/// Every system with every keyboard library.
fn everywhere() -> Vec<(KeyPlatform, KeyboardImplementation)> {
    let mut all = Vec::new();
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        for library in [
            KeyboardImplementation::HandyKeys,
            KeyboardImplementation::Tauri,
        ] {
            all.push((platform, library));
        }
    }
    all
}

/// What `steps` come to with the keys of `values`, each dictation ended
/// processed until its [`Busy::Done`], and whether the run beside the
/// coordinator decided otherwise than it at some step.
fn run(
    values: &ProfileValues,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    steps: &[Busy],
) -> (Vec<Did>, Option<String>) {
    let profiles = [values.clone()];
    let mut today = Today::starting(values.clone(), platform, library, Leave::default()).busy();
    let mut difference = None;
    for step in steps {
        match *step {
            Busy::Key(key) => today.feed(key, &profiles),
            Busy::Done(ms) => today.done(ms),
            Busy::Cancel(ms) => today.cancel(ms),
        }
        if difference.is_none() {
            difference = today.follow_difference().map(str::to_string);
        }
    }
    (today.did().to_vec(), difference)
}

/// What a sequence came to with either run: how many dictations started, a
/// secret start of a hold shortcut alone (macOS with handy-keys) included,
/// how many ended, were cut to an instruction, and were cancelled.
#[derive(Debug, Default)]
struct Came {
    starts: usize,
    ends: usize,
    instructions: usize,
    cancels: usize,
}

fn came(did: &[Did]) -> Came {
    let count = |of: fn(&Did) -> bool| did.iter().filter(|did| of(did)).count();
    Came {
        starts: count(|did| matches!(did, Did::Start | Did::StartSecret)),
        ends: count(|did| matches!(did, Did::End(_))),
        instructions: count(|did| matches!(did, Did::Instruction)),
        cancels: count(|did| matches!(did, Did::Cancel)),
    }
}

/// What `steps` come to where the run by the rules decides, in the complete
/// workflow, by the whole way of the app ([`Desk`]).
fn by_the_rules(
    values: &ProfileValues,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    steps: &[Busy],
) -> Came {
    switched_on(|| {
        let mut settings = crate::settings::get_default_settings();
        values.apply_to(&mut settings);
        settings.workflow = None;
        settings.keyboard_implementation = library;
        settings.hold_threshold_ms = HOLD_MS;
        let mut desk = Desk::new(&settled(settings, platform), platform, library).by_rules();
        desk.busy = true;
        for step in steps {
            match *step {
                Busy::Key(Down(ms, keys)) => {
                    desk.until(ms);
                    // The system's repeat of a key that is down.
                    match desk.is_down(keys) {
                        true => desk.comes_again(keys),
                        false => desk.press_after(0, keys),
                    }
                }
                Busy::Key(Up(ms, keys)) => {
                    desk.until(ms);
                    desk.release_after(0, keys);
                }
                Busy::Key(Command(ms, name)) => {
                    desk.until(ms);
                    desk.commanded(name);
                }
                Busy::Key(key) => unreachable!("{key:?} is in no sequence here"),
                Busy::Done(ms) => {
                    desk.until(ms);
                    desk.finish();
                }
                Busy::Cancel(ms) => {
                    desk.until(ms);
                    desk.command(super::Command::Cancel);
                }
            }
        }
        let did = desk.did();
        let count = |what: &str| did.iter().filter(|did| did.starts_with(what)).count();
        Came {
            starts: count("start_recording") + count("start_secret"),
            ends: count("stop_recording"),
            instructions: count("start_instruction"),
            cancels: count("cancel"),
        }
    })
}

/// Runs `steps` everywhere and checks `expect` on what each came to.
fn everywhere_with(steps: &[Busy], expect: impl Fn(&Came) -> bool) {
    on(&everywhere(), steps, expect);
}

/// Everywhere but on Linux, which registers no end and no instruction
/// shortcut during a recording (`shortcut::profile_sync`): their keys
/// never reach the coordinator there.
fn where_ends_are_registered() -> Vec<(KeyPlatform, KeyboardImplementation)> {
    everywhere()
        .into_iter()
        .filter(|(platform, _)| *platform != KeyPlatform::Linux)
        .collect()
}

/// Runs `steps` on each of `systems` and checks `expect` on what each came
/// to.
fn on(
    systems: &[(KeyPlatform, KeyboardImplementation)],
    steps: &[Busy],
    expect: impl Fn(&Came) -> bool,
) {
    let values = super::workflow::values();
    let mut wrong = Vec::new();
    for &(platform, library) in systems {
        let (did, _) = run(&values, platform, library, steps);
        if !expect(&came(&did)) {
            wrong.push(format!("{platform:?} {library:?}: {did:?}"));
        }
        let did = by_the_rules(&values, platform, library, steps);
        if !expect(&did) {
            wrong.push(format!("{platform:?} {library:?}, by the rules: {did:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn key(key: Key) -> Busy {
    Busy::Key(key)
}

#[test]
fn a_start_key_released_while_its_dictation_is_processed_starts_the_next_one() {
    // Tapped, spoken, tapped again, and let go of only once the dictation
    // is processed: the next press, in rest, starts a dictation.
    let steps = [
        key(Down(0, START)),
        key(Up(100, START)),
        key(Down(1000, START)),
        key(Up(1200, START)),
        Busy::Done(1500),
        key(Down(3000, START)),
        key(Up(3100, START)),
    ];
    everywhere_with(&steps, |did| did.starts == 2 && did.ends == 1);
}

#[test]
fn a_start_key_released_after_its_dictation_is_processed_starts_the_next_one() {
    // The counter-check: let go of once the coordinator is idle again.
    let steps = [
        key(Down(0, START)),
        key(Up(100, START)),
        key(Down(1000, START)),
        Busy::Done(1500),
        key(Up(1600, START)),
        key(Down(3000, START)),
        key(Up(3100, START)),
    ];
    everywhere_with(&steps, |did| did.starts == 2 && did.ends == 1);
}

#[test]
fn a_start_key_held_through_the_processing_starts_nothing_with_its_repeats() {
    // The key that ended the dictation stays down while it is processed,
    // and the system's repeats of it come afterwards: they start nothing.
    // Once it went up, its next press starts the next dictation.
    let steps = [
        key(Down(0, START)),
        key(Up(100, START)),
        key(Down(1000, START)),
        Busy::Done(1500),
        key(Down(1600, START)),
        key(Down(1700, START)),
        key(Down(1800, START)),
    ];
    everywhere_with(&steps, |did| did.starts == 1 && did.ends == 1);
    let then = [
        key(Up(1900, START)),
        key(Down(3000, START)),
        key(Up(3100, START)),
    ];
    everywhere_with(&[&steps[..], &then[..]].concat(), |did| {
        did.starts == 2 && did.ends == 1
    });
}

#[test]
fn a_held_start_key_released_after_an_end_key_while_processed_starts_the_next_one() {
    // ⌃Space held, ⇧↩ ends the dictation while it is still down, and it
    // goes up while the dictation is processed.
    let steps = [
        key(Down(0, START)),
        key(Down(800, END)),
        key(Up(900, END)),
        key(Up(1200, START)),
        Busy::Done(1500),
        key(Down(3000, START)),
        key(Up(3100, START)),
    ];
    on(&where_ends_are_registered(), &steps, |did| {
        did.starts == 2 && did.ends == 1
    });
}

#[test]
fn a_hold_key_alone_released_while_processed_starts_the_next_one() {
    // ⌃⇧Space ends a tapped recording as an end on its combination and
    // goes up while the dictation is processed; then it is held as the
    // hold shortcut alone, and the next press ends that one.
    let steps = [
        key(Down(0, START)),
        key(Up(100, START)),
        key(Down(1000, HOLD)),
        key(Up(1200, HOLD)),
        Busy::Done(1500),
        key(Down(3000, HOLD)),
        key(Up(3900, HOLD)),
        Busy::Done(4500),
    ];
    everywhere_with(&steps, |did| did.starts == 2 && did.ends == 2);
}

#[test]
fn a_held_hold_key_released_while_processed_starts_the_next_one() {
    // ⌃Space held is the hold shortcut on it: it ends at its release.
    let steps = [
        key(Down(0, START)),
        key(Up(800, START)),
        key(Down(1000, START)),
        key(Up(1200, START)),
        Busy::Done(1500),
        key(Down(3000, START)),
        key(Up(3800, START)),
        Busy::Done(4500),
        key(Down(6000, START)),
        key(Up(6100, START)),
    ];
    // The press at 1000 comes while the first is processed: remembered,
    // released as a tap, it starts locked once the first is done, and the
    // press at 3000 ends it, its key going up while that one is processed;
    // the press at 6000 starts a third.
    everywhere_with(&steps, |did| did.starts == 3 && did.ends == 2);
}

#[test]
fn an_end_key_released_while_processed_leaves_the_next_dictation_its_end() {
    let steps = [
        key(Down(0, START)),
        key(Up(100, START)),
        key(Down(1000, END)),
        key(Up(1200, END)),
        Busy::Done(1500),
        key(Down(3000, START)),
        key(Up(3100, START)),
        key(Down(4000, END)),
        key(Up(4100, END)),
    ];
    on(&where_ends_are_registered(), &steps, |did| {
        did.starts == 2 && did.ends == 2
    });
}

#[test]
fn an_instruction_key_released_while_processed_cuts_the_next_dictation() {
    // ⇥ cuts the recording to the instruction and is still down when ⇧↩
    // ends it; it goes up while the dictation is processed. In the next
    // dictation its press cuts to the instruction again.
    let steps = [
        key(Down(0, START)),
        key(Up(100, START)),
        key(Down(1000, INSTRUCTION)),
        key(Down(1500, END)),
        key(Up(1600, END)),
        key(Up(1800, INSTRUCTION)),
        Busy::Done(2000),
        key(Down(3000, START)),
        key(Up(3100, START)),
        key(Down(4000, INSTRUCTION)),
        key(Up(4100, INSTRUCTION)),
        key(Down(5000, END)),
        key(Up(5100, END)),
    ];
    on(&where_ends_are_registered(), &steps, |did| {
        did.starts == 2 && did.ends == 2 && did.instructions == 2
    });
}

#[test]
fn a_tap_remembered_while_processed_starts_and_its_key_starts_again_later() {
    // A tap while the first dictation is processed is remembered and
    // starts once it is done, released before or after that; its next
    // press ends it, and the press after that starts a third.
    for release in [1400, 1550] {
        let mut steps = vec![
            key(Down(0, START)),
            key(Up(100, START)),
            key(Down(1000, START)),
            key(Up(1100, START)),
            key(Down(1300, START)),
        ];
        if release < 1500 {
            steps.push(key(Up(release, START)));
            steps.push(Busy::Done(1500));
        } else {
            steps.push(Busy::Done(1500));
            steps.push(key(Up(release, START)));
        }
        steps.extend([
            key(Down(3000, START)),
            key(Up(3100, START)),
            Busy::Done(3500),
            key(Down(5000, START)),
            key(Up(5100, START)),
        ]);
        everywhere_with(&steps, |did| did.starts == 3 && did.ends == 2);
    }
}

#[test]
fn a_start_key_released_after_a_cancel_while_processed_starts_the_next_one() {
    let steps = [
        key(Down(0, START)),
        key(Up(100, START)),
        key(Down(1000, START)),
        Busy::Cancel(1100),
        key(Up(1200, START)),
        Busy::Done(1500),
        key(Down(3000, START)),
        key(Up(3100, START)),
    ];
    everywhere_with(&steps, |did| did.starts == 2 && did.ends == 1);
}

#[test]
fn a_start_key_released_beside_a_command_while_processed_starts_the_next_one() {
    // A command from outside while the dictation is processed, the key
    // going up beside it: once the coordinator is idle again and whatever
    // the command started is over, the key's next press starts.
    let steps = [
        key(Down(0, START)),
        key(Up(100, START)),
        key(Down(1000, START)),
        key(Command(1100, TOGGLE)),
        key(Up(1200, START)),
        Busy::Done(1500),
        key(Command(2000, TOGGLE)),
        Busy::Done(2500),
        key(Down(3000, START)),
        key(Up(3100, START)),
    ];
    everywhere_with(&steps, |did| did.starts == 3 && did.ends == 2);
}

#[test]
fn a_release_in_its_grace_when_an_end_key_ends_the_dictation_is_not_lost() {
    // ⌃Space held past its hold time goes up, and ⇧↩ ends the dictation
    // within the release's grace: the release is let go of with the
    // recording, and the key is up all the same.
    let steps = [
        key(Down(0, START)),
        key(Up(800, START)),
        key(Down(820, END)),
        key(Up(900, END)),
        Busy::Done(1500),
        key(Down(3000, START)),
        key(Up(3100, START)),
    ];
    on(&where_ends_are_registered(), &steps, |did| {
        did.starts == 2 && did.ends == 1
    });
}

#[test]
fn a_release_in_its_grace_when_a_cancel_comes_is_not_lost() {
    let steps = [
        key(Down(0, START)),
        key(Up(800, START)),
        Busy::Cancel(820),
        key(Down(3000, START)),
        key(Up(3100, START)),
    ];
    everywhere_with(&steps, |did| did.starts == 2 && did.cancels > 0);
}

#[test]
fn the_run_beside_the_coordinator_never_differs_from_it_after_a_release_while_processed() {
    let steps = [
        key(Down(0, START)),
        key(Up(100, START)),
        key(Down(1000, START)),
        key(Up(1200, START)),
        Busy::Done(1500),
        key(Down(3000, START)),
        key(Up(3100, START)),
        key(Down(4000, START)),
        key(Up(4100, START)),
    ];
    let values = super::workflow::values();
    for (platform, library) in everywhere() {
        let (_, difference) = run(&values, platform, library, &steps);
        assert_eq!(difference, None, "{platform:?} {library:?}");
    }
}

#[test]
fn the_run_beside_the_coordinator_never_differs_from_it_at_a_press_remembered_while_processed() {
    // A press remembered while the dictation is processed starts once it
    // is done, outside the workflow (`follow`): the run stays out of step
    // until the coordinator is at rest again, without a difference. A
    // tap of the start key, released before or after the end of the
    // processing, and a hold of the hold shortcut alone (on macOS with
    // handy-keys a tap-through press: its hold reported meanwhile).
    let tapped = |release: u64| {
        let mut steps = vec![
            key(Down(0, START)),
            key(Up(100, START)),
            key(Down(1000, START)),
            key(Up(1100, START)),
            key(Down(1300, START)),
        ];
        if release < 1500 {
            steps.extend([key(Up(release, START)), Busy::Done(1500)]);
        } else {
            steps.extend([Busy::Done(1500), key(Up(release, START))]);
        }
        steps.extend([
            key(Down(3000, START)),
            key(Up(3100, START)),
            Busy::Done(3500),
        ]);
        steps
    };
    let held = vec![
        key(Down(0, START)),
        key(Up(100, START)),
        key(Down(1000, START)),
        key(Up(1100, START)),
        key(Down(1300, HOLD)),
        Busy::Done(2500),
        key(Up(3000, HOLD)),
        Busy::Done(3500),
    ];
    let values = super::workflow::values();
    let mut wrong = Vec::new();
    for steps in [tapped(1400), tapped(1550), held] {
        for (platform, library) in everywhere() {
            let (did, difference) = run(&values, platform, library, &steps);
            let came = came(&did);
            if came.starts != 2 || came.ends != 2 {
                wrong.push(format!("{platform:?} {library:?}: {did:?}"));
            }
            if let Some(difference) = difference {
                wrong.push(format!("{platform:?} {library:?}: {difference}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
