//! The tests of the queue: each rule by itself; every short sequence and
//! many long random ones against a second description of the rules
//! ([`told`]); the lists of `workflow-rules.json`; and the ways of
//! `rules_cases.json` that begin while a dictation is worked on ([`player`]).
//! Beside that, real workflows on a computer that fails ([`world`]), and
//! what no workflow should ask for ([`unruly`]).

pub(crate) mod player;
mod told;
mod unruly;
mod world;

use super::*;
use Recording::{Instruction, Secret, Text};

pub(crate) const RULES: &str = include_str!("../workflow-rules.json");

/// The actions of an exit at a press of `keys`.
fn press(keys: &str, does: &[Action]) -> Actions {
    at(On::Press, Some(keys), does)
}

fn at(on: On, keys: Option<&str>, does: &[Action]) -> Actions {
    Actions {
        from: Source {
            layer: None,
            exit: "x".to_string(),
            on,
            keys: keys.map(str::to_string),
            pressed: None,
            start: None,
        },
        steps: does.iter().cloned().map(Step::of).collect(),
        at: None,
    }
}

const END: [Action; 4] = [
    Action::StopRecording,
    Action::Recognize,
    Action::History,
    Action::Insert,
];
const CUT: [Action; 3] = [
    Action::StopRecording,
    Action::Recognize,
    Action::StartInstruction,
];

fn start() -> Actions {
    press("ctrl+space", &[Action::StartRecording])
}

fn end() -> Actions {
    press("ctrl+space", &END)
}

/// The number and the kind of the one start in `orders`.
fn started(orders: &[Order]) -> (DictationNr, Recording) {
    match orders {
        [Order::Start { nr, recording, .. }] => (*nr, *recording),
        other => panic!("one start, not {other:?}"),
    }
}

/// A queue while a dictation is worked on, and its number.
fn busy() -> (Orders, DictationNr) {
    let mut orders = Orders::default();
    let (nr, _) = started(&orders.take(start()));
    let ended = orders.take(end());
    assert!(matches!(ended[..], [Order::End { nr: of, .. }] if of == nr));
    (orders, nr)
}

#[test]
fn a_start_begins_at_once_where_nothing_is_worked_on() {
    let mut orders = Orders::default();
    let taken = orders.take(start());
    let (nr, _) = started(&taken);
    let from = start().from;
    let step = Step::of(Action::StartRecording);
    assert_eq!(
        taken,
        [Order::Start {
            nr,
            recording: Text,
            from,
            step
        }]
    );
    assert_eq!(orders.recorder(), Recorder::Records(Text));
}

#[test]
fn an_end_carries_its_steps_and_its_exit() {
    let mut orders = Orders::default();
    let (nr, _) = started(&orders.take(start()));
    let ends = end();
    let (from, steps) = (ends.from.clone(), ends.steps.clone());
    assert_eq!(
        orders.take(ends),
        [Order::End {
            nr,
            from,
            steps,
            kept: KeptKeys::default()
        }]
    );
    assert_eq!(orders.recorder(), Recorder::Nothing);
    assert!(orders.at_work());
}

#[test]
fn a_start_waits_for_the_last_dictation_and_keeps_its_exit() {
    for (action, recording) in [
        (Action::StartRecording, Text),
        (Action::StartSecret, Secret),
        (Action::StartInstruction, Instruction),
    ] {
        let (mut orders, last) = busy();
        let mut asks = press("ctrl+f8", &[action]);
        asks.from.layer = Some("work".to_string());
        assert_eq!(orders.take(asks.clone()), []);
        assert_eq!(orders.recorder(), Recorder::Waits(recording));
        let begins = orders.worked(last);
        let (nr, _) = started(&begins);
        assert_ne!(nr, last);
        let (from, step) = (asks.from, asks.steps[0].clone());
        assert_eq!(
            begins,
            [Order::Start {
                nr,
                recording,
                from,
                step
            }]
        );
        assert_eq!(orders.recorder(), Recorder::Records(recording));
    }
}

#[test]
fn a_recording_ended_or_dropped_before_it_began_never_was() {
    for (first, last) in [
        (Action::StartRecording, &END[..]),
        (Action::StartRecording, &[Action::DiscardRecording]),
        (Action::StartSecret, &[Action::DiscardRecording]),
        (Action::StartInstruction, &END),
        // An instruction for a recording that never began.
        (Action::StartRecording, &CUT),
    ] {
        let (mut orders, nr) = busy();
        orders.take(press("ctrl+space", &[first]));
        assert_eq!(orders.take(press("ctrl+space", last)), [], "{last:?}");
        assert_eq!(orders.recorder(), Recorder::Nothing, "{last:?}");
        assert_eq!(orders.worked(nr), [], "{last:?}");
        assert!(orders.is_quiet(), "{last:?}");
    }
}

#[test]
fn a_key_goes_on_at_once_while_a_start_waits() {
    let (mut orders, nr) = busy();
    orders.take(press("x", &[Action::StartSecret]));
    let types = [Action::DiscardRecording, Action::PassKey];
    let types = at(On::Release, Some("x"), &types);
    let (from, step) = (types.from.clone(), types.steps[1].clone());
    assert_eq!(orders.take(types), [Order::PassKey { from, step }]);
    assert_eq!(orders.worked(nr), []);
}

#[test]
fn a_secret_start_held_while_it_waits_begins_open() {
    let (mut orders, nr) = busy();
    orders.take(press("x", &[Action::StartSecret]));
    let held = at(On::Time, Some("x"), &[Action::RevealRecording]);
    assert_eq!(orders.take(held), []);
    assert_eq!(orders.recorder(), Recorder::Waits(Text));
    let begins = orders.worked(nr);
    assert_eq!(started(&begins).1, Text);
}

#[test]
fn a_cut_leaves_the_microphone_open_and_waits_for_nothing() {
    let mut orders = Orders::default();
    let (nr, _) = started(&orders.take(start()));
    let cuts = press("tab", &CUT);
    let (from, steps) = (cuts.from.clone(), cuts.steps.clone());
    assert_eq!(
        orders.take(cuts),
        [Order::Cut {
            nr,
            goes_on_as: nr,
            recording: Instruction,
            from,
            steps
        }]
    );
    assert_eq!(orders.recorder(), Recorder::Records(Instruction));
    assert!(!orders.at_work(), "it is one dictation until its end");
    assert!(matches!(orders.take(end())[..], [Order::End { nr: of, .. }] if of == nr));
}

/// No workflow can have it by the rules of today; were it to, it is a cut.
#[test]
fn an_exit_that_ends_a_text_and_starts_the_next_is_a_cut_too() {
    let mut orders = Orders::default();
    let (first, _) = started(&orders.take(start()));
    let mut does = END.to_vec();
    does.push(Action::StartRecording);
    let cut = orders.take(press("tab", &does));
    let [Order::Cut { nr, goes_on_as, .. }] = cut[..] else {
        panic!("{cut:?}");
    };
    assert_eq!(nr, first);
    assert_ne!(goes_on_as, first);
    assert_eq!(orders.recorder(), Recorder::Records(Text));
    orders.take(end());
    orders.take(start());
    assert_eq!(orders.worked(goes_on_as), [], "both are waited for");
    assert_eq!(started(&orders.worked(first)).1, Text);
}

#[test]
fn a_recording_that_was_not_cut_records_its_text_on() {
    let mut orders = Orders::default();
    let (nr, _) = started(&orders.take(start()));
    orders.take(press("tab", &CUT));
    orders.not_cut(nr);
    assert_eq!(orders.recorder(), Recorder::Records(Text));
}

#[test]
fn only_the_dictations_own_end_counts() {
    let (mut orders, first) = busy();
    orders.take(start());
    let (second, _) = started(&orders.worked(first));
    assert_eq!(orders.worked(first), [], "named before");
    assert_eq!(orders.recorder(), Recorder::Records(Text));
    orders.take(end());
    orders.take(start());
    assert_eq!(orders.worked(first), [], "another's");
    assert_eq!(orders.recorder(), Recorder::Waits(Text));
    started(&orders.worked(second));
}

#[test]
fn after_a_crash_the_old_dictations_end_counts_for_nothing() {
    let (mut orders, old) = busy();
    orders.take(start());
    assert_eq!(orders.start_over(), [], "nothing was recorded");
    assert!(orders.is_quiet());
    let (new, _) = started(&orders.take(start()));
    assert_eq!(orders.worked(old), []);
    assert_eq!(orders.recorder(), Recorder::Records(Text));
    orders.take(end());
    orders.take(start());
    assert_eq!(orders.worked(old), []);
    assert_eq!(orders.recorder(), Recorder::Waits(Text));
    started(&orders.worked(new));
}

#[test]
fn a_crash_drops_what_records() {
    let mut orders = Orders::default();
    let (nr, was) = started(&orders.take(start()));
    assert_eq!(orders.start_over(), [Order::Discard { nr, was }]);
    assert_eq!(orders.recorder(), Recorder::Nothing);
}

#[test]
fn a_start_waits_for_a_dictation_of_no_workflow() {
    let mut orders = Orders::default();
    let outside = orders.at_work_from_outside();
    assert_eq!(orders.take(start()), []);
    started(&orders.worked(outside));
}

fn found(recording: bool, processing: bool, again: bool, inserting: bool) -> [Order; 1] {
    [Order::Cancel(Cancelling {
        recording,
        processing,
        again,
        inserting,
    })]
}

#[test]
fn a_cancel_empties_the_queue_and_cuts_the_work_short() {
    let (mut orders, nr) = busy();
    orders.take(start());
    assert_eq!(orders.cancel(), found(false, true, false, false));
    assert_eq!(orders.recorder(), Recorder::Nothing);
    assert_eq!(orders.cancel(), found(false, true, true, false));
    // It is at work until it says otherwise, and what is asked for then
    // waits for it.
    assert_eq!(orders.take(start()), []);
    let (next, _) = started(&orders.worked(nr));
    assert_eq!(orders.cancel(), found(true, false, false, false));
    assert_eq!(orders.worked(next), []);
    assert_eq!(orders.cancel(), found(false, false, false, false));
    assert!(orders.is_quiet());
}

#[test]
fn a_cancel_cuts_putting_a_text_in_short_while_nothing_newer_shows() {
    let inserts = || {
        let (mut orders, nr) = busy();
        orders.inserting(nr);
        orders.worked(nr);
        (orders, nr)
    };
    let (mut orders, nr) = inserts();
    assert_eq!(orders.cancel(), found(false, false, false, true));
    assert_eq!(orders.cancel(), found(false, false, false, false));
    orders.inserted(nr);
    assert!(orders.is_quiet());
    // The next dictation's end makes a new cancel of it, as ever.
    let (mut orders, _) = inserts();
    orders.cancel();
    orders.take(start());
    let ended = orders.take(end());
    let [Order::End { nr, .. }] = ended[..] else {
        panic!("{ended:?}");
    };
    orders.worked(nr);
    assert_eq!(orders.cancel(), found(false, false, false, true));
    // A start doesn't wait for it; one that shows is newer, a secret one
    // isn't.
    let (mut orders, _) = inserts();
    started(&orders.take(start()));
    assert_eq!(orders.cancel(), found(true, false, false, false));
    let (mut orders, _) = inserts();
    started(&orders.take(press("x", &[Action::StartSecret])));
    assert_eq!(orders.cancel(), found(true, false, false, true));
    // Beside the work of a newer one, and while a start waits for that.
    let (mut orders, _) = inserts();
    orders.take(start());
    orders.take(end());
    orders.take(start());
    assert_eq!(orders.cancel(), found(false, true, false, false));
    assert_eq!(orders.cancel(), found(false, true, true, true));
}

#[test]
fn a_recording_that_breaks_off_leaves_nothing_to_end() {
    let mut orders = Orders::default();
    let (first, _) = started(&orders.take(start()));
    orders.broke_off(first);
    assert_eq!(orders.recorder(), Recorder::Nothing);
    assert_eq!(orders.take(end()), []);
    let (second, _) = started(&orders.take(start()));
    orders.broke_off(first);
    assert_eq!(orders.recorder(), Recorder::Records(Text), "another's");
    // An exit for a microphone that went away still ends the recording.
    let saves = at(On::Unknown("fail".into()), None, &END[..3]);
    assert!(matches!(orders.take(saves)[..], [Order::End { nr, .. }] if nr == second));
    orders.broke_off(second);
    assert!(orders.at_work());
}

#[test]
fn while_a_start_waits_only_its_own_key_or_command_counts() {
    let (mut orders, _) = busy();
    let other = || press("escape", &END);
    assert_eq!(orders.meets(&other()), Meets::Taken, "nothing waits");
    orders.take(start());
    assert_eq!(orders.meets(&end()), Meets::Taken);
    // The left one is one key of the either-sided combination.
    let left = press("ctrl_left+space", &END);
    assert_eq!(orders.meets(&left), Meets::Taken);
    assert_eq!(orders.meets(&other()), Meets::LeftOut);
    let command = |name: &str| at(On::Command, Some(name), &END);
    assert_eq!(orders.meets(&command("toggle")), Meets::LeftOut);
    let held = at(On::Time, Some("f9"), &[]);
    assert_eq!(orders.meets(&held), Meets::Taken);
    let up = at(On::Release, Some("f9"), &END);
    assert_eq!(orders.meets(&up), Meets::Taken);
    // An exit of its own for a cancel is heard as well.
    let cancels = at(
        On::Unknown("cancel".into()),
        None,
        &[Action::DiscardRecording],
    );
    assert_eq!(orders.meets(&cancels), Meets::Taken);

    let (mut orders, _) = busy();
    orders.take(at(On::Command, Some("toggle"), &[Action::StartRecording]));
    assert_eq!(orders.meets(&command("toggle")), Meets::Taken);
    assert_eq!(
        orders.meets(&command("toggle_post_process")),
        Meets::LeftOut
    );
    assert_eq!(orders.meets(&press("toggle", &END)), Meets::LeftOut);
}

#[test]
fn an_exit_that_starts_an_instruction_is_left_out_while_a_start_waits() {
    let (mut orders, nr) = busy();
    assert_eq!(orders.meets(&press("tab", &CUT)), Meets::Taken);
    orders.take(start());
    assert_eq!(orders.meets(&press("tab", &CUT)), Meets::LeftOut);
    assert_eq!(orders.meets(&press("ctrl+space", &CUT)), Meets::LeftOut);
    let held = at(On::Time, Some("ctrl+space"), &CUT);
    assert_eq!(orders.meets(&held), Meets::LeftOut);
    let up = at(On::Release, Some("ctrl+space"), &CUT);
    assert_eq!(orders.meets(&up), Meets::BreaksOff);
    orders.give_up_waiting();
    assert_eq!(orders.recorder(), Recorder::Nothing);
    assert_eq!(orders.worked(nr), []);
    orders.take(start());
    assert_eq!(orders.meets(&press("tab", &CUT)), Meets::Taken, "it began");
}

#[test]
fn an_exit_that_only_drops_a_secret_start_counts_while_that_waits() {
    let drops = [Action::DiscardRecording, Action::PassKey];
    let drops_and_starts = [Action::DiscardRecording, Action::StartRecording];
    let (mut orders, nr) = busy();
    orders.take(press("x", &[Action::StartSecret]));
    assert_eq!(orders.meets(&press("y", &drops)), Meets::Taken);
    assert_eq!(orders.meets(&press("y", &drops_and_starts)), Meets::LeftOut);
    assert_eq!(
        orders.meets(&press("y", &[Action::PassKey])),
        Meets::LeftOut
    );
    let did = orders.take(press("y", &drops));
    assert!(matches!(did[..], [Order::PassKey { .. }]), "{did:?}");
    assert_eq!(orders.recorder(), Recorder::Nothing);
    assert_eq!(orders.worked(nr), []);
    let (mut orders, _) = busy();
    orders.take(start());
    assert_eq!(
        orders.meets(&press("y", &drops)),
        Meets::LeftOut,
        "it shows"
    );
}

/// The lists here are the ones of the rules.
#[test]
fn the_queue_is_the_one_of_the_rules() {
    let rules: serde_json::Value = serde_json::from_str(RULES).unwrap();
    let queue = &rules["queue"];
    let names = |of: &[Action]| -> Vec<String> { of.iter().cloned().map(String::from).collect() };
    let list = |name: &str| -> Vec<String> { serde_json::from_value(queue[name].clone()).unwrap() };
    assert_eq!(list("steps"), names(&STARTS.map(|(start, _)| start)));
    assert_eq!(
        list("left_out_while_waiting"),
        names(&LEFT_OUT_WHILE_WAITING)
    );
    assert_eq!(queue["until"], serde_json::json!({"at_work": ["no"]}));
    let cut = [Action::StopRecording, Action::StartInstruction];
    assert_eq!(list("cut"), names(&cut));
    assert_eq!(
        list("heard_while_waiting"),
        [
            "what_asks_for_the_start",
            "what_only_drops_a_secret_start",
            "hold",
            "release",
            "cancel",
            "switch"
        ]
    );
}

// ---- Every short sequence, and long random ones ------------------------------

/// What `did` says of `log`, held against what is [`told`] of it, and
/// against what must hold whatever is told.
fn holds(log: &[told::Happens]) {
    let did = told::Did::of(log);
    let expected = told::told(log);
    if let Some(at) = (0..log.len()).find(|at| did.seen[*at] != expected[*at]) {
        panic!(
            "{log:?}\nat {at}\n did: {:?}\ntold: {:?}",
            did.seen[at], expected[at]
        );
    }
    did.assert_sound(log);
}

/// The shortest beginning of `log` that fails, for a long one.
fn holds_or_shortest(log: &[told::Happens]) {
    let fails = |log: &[told::Happens]| std::panic::catch_unwind(|| holds(log)).is_err();
    if !fails(log) {
        return;
    }
    let mut log = log.to_vec();
    let mut at = 0;
    while at < log.len() {
        let mut less = log.clone();
        less.remove(at);
        if fails(&less) {
            log = less;
            at = 0;
        } else {
            at += 1;
        }
    }
    holds(&log);
    unreachable!("{log:?} failed before");
}

fn every(of: &[told::Happens], length: usize) -> u64 {
    fn go(of: &[told::Happens], left: usize, log: &mut Vec<told::Happens>) -> u64 {
        if left == 0 {
            holds(log);
            return 1;
        }
        let mut count = 0;
        for one in of {
            log.push(*one);
            count += go(of, left - 1, log);
            log.pop();
        }
        count
    }
    go(of, length, &mut Vec::new())
}

#[test]
fn every_short_sequence_does_what_the_rules_tell() {
    // Shorter ones are the beginnings of these.
    let all = every(&told::ALL, 4);
    assert_eq!(all, (told::ALL.len() as u64).pow(4));
    let few = every(&told::FEW, 7);
    assert_eq!(few, (told::FEW.len() as u64).pow(7));
}

/// The same one longer: `cargo test -p danywhere-core --lib --
/// --ignored every_longer_sequence`.
#[test]
#[ignore = "2.5 million sequences take about a minute"]
fn every_longer_sequence_does_what_the_rules_tell() {
    every(&told::ALL, 5);
}

#[test]
fn random_sequences_do_what_the_rules_tell() {
    // xorshift64: the same sequences on every run and system.
    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
    let mut next = |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % below as u64) as usize
    };
    for _ in 0..20_000 {
        let length = 5 + next(40);
        let log: Vec<_> = (0..length)
            .map(|_| told::ALL[next(told::ALL.len())])
            .collect();
        holds_or_shortest(&log);
    }
}

// ---- The ways of the rules while a dictation is worked on --------------------

#[test]
fn the_ways_of_the_rules_while_a_dictation_is_worked_on() {
    let ways = player::ways_at_work();
    assert_eq!(ways.len(), 14);
    for (name, workflow, way) in ways {
        let mut player = player::Player::at_work(&workflow);
        for (at, step) in way.iter().enumerate() {
            let keys = step["keys"].as_str().unwrap_or_default();
            player.cut_fails = step["cut"] == "fails";
            player.does(step["on"].as_str().unwrap(), keys);
            let said = (player.state, player.shown(), player.texts);
            let expected = (
                step["state"].as_u64().unwrap() as u32,
                step["recorder"].as_str().unwrap(),
                step["texts"].as_u64().unwrap() as u32,
            );
            assert_eq!(said, expected, "{name}, step {at}");
        }
    }
}
