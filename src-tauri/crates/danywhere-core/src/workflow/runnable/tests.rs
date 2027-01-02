//! Which boxes run, at small workflows made for one rule each, and that every
//! box of a workflow the app makes or has stored runs.

use super::*;
use crate::workflow::evaluator::Down as KeyDown;
use crate::workflow::model::{On, Step};
use crate::workflow::tests::exit;

mod all_run;
mod at_rest;
mod held;
mod other_key;

/// The steps of an end with its text.
const END: &[Action] = &[
    Action::StopRecording,
    Action::Recognize,
    Action::History,
    Action::Insert,
];
const START: &[Action] = &[Action::StartRecording];
const DISCARD: &[Action] = &[Action::DiscardRecording];
const NOTHING: &[Action] = &[];

/// A box: the state it leaves, its event, its key, where it leads, its steps.
type Drawn<'a> = (u32, On, &'a str, u32, &'a [Action]);

/// The name of a box in these tests: `1 press f6`.
fn name(from: u32, on: &On, keys: &str) -> String {
    format!("{from} {} {keys}", on.name())
}

fn flow(boxes: &[Drawn]) -> Workflow {
    let mut workflow = Workflow::new(300);
    for (from, on, keys, to, steps) in boxes {
        let steps = steps.iter().cloned().map(Step::of).collect();
        let id = name(*from, on, keys);
        let made = exit(&id, *from, on.clone(), Some(keys), *to, steps);
        workflow.exits.push(made);
    }
    workflow
}

/// Every box that doesn't run: its name, the keys down there, what it lacks.
fn not_running(boxes: &[Drawn]) -> Vec<(String, Vec<String>, Vec<Lacks>)> {
    let found = Runnable::of(&flow(boxes));
    let not_running = found.not_running().iter();
    not_running
        .map(|one| (one.id.clone(), one.down.clone(), one.lacks.clone()))
        .collect()
}

fn assert_all_run(boxes: &[Drawn]) {
    let found = not_running(boxes);
    assert!(found.is_empty(), "{found:?}");
}

fn lacks(name: &str, down: &[&str], lacks: Lacks) -> (String, Vec<String>, Vec<Lacks>) {
    let down = down.iter().map(|keys| keys.to_string()).collect();
    (name.to_string(), down, vec![lacks])
}

fn release(keys: &str, state: u32) -> Lacks {
    let keys = vec![keys.to_string()];
    Lacks::Release { keys, state }
}

/// No box ends the recording in `state`, where `keys` are down.
fn no_end(state: u32, keys: &[&str]) -> Lacks {
    let keys = keys.iter().map(|key| key.to_string()).collect();
    Lacks::EndOfRecording { state, keys }
}

fn down_at_rest(keys: &str, exit: &str) -> Lacks {
    let keys = vec![keys.to_string()];
    let exit = exit.to_string();
    Lacks::DownAtRest { keys, exit }
}

fn step(action: Action, need: Need, exit: &str, recorded: Recorded) -> Lacks {
    let exit = exit.to_string();
    Lacks::Step {
        action,
        need,
        exit,
        recorded,
    }
}

/// Whether the box runs where the keys `down` are, each with whether its hold
/// time passed.
fn runs_at(boxes: &[Drawn], name: &str, down: &[(&str, bool)]) -> bool {
    let from = flow(boxes)
        .exits
        .iter()
        .find(|exit| exit.id == name)
        .unwrap()
        .from;
    let recording = crate::workflow::phases_of(&flow(boxes)).of(from)[0].into();
    runs_during(boxes, name, down, recording)
}

/// [`runs_at`] on a way that comes with `recording`.
fn runs_during(boxes: &[Drawn], name: &str, down: &[(&str, bool)], recording: Recording) -> bool {
    let workflow = flow(boxes);
    let exit = workflow.triggers().find(|exit| exit.id == name).unwrap();
    let down = down.iter().map(|(keys, held)| KeyDown {
        keys: keys.to_string(),
        reported: keys.to_string(),
        since_ms: 0,
        held: *held,
        other: false,
        held_back: false,
        began: false,
        shows: false,
    });
    let place = Place {
        state: exit.from,
        recording,
        down: down.collect(),
        ..Place::rest()
    };
    Runnable::of(&workflow).runs(&place, exit)
}

/// A start key that isn't held, and an end whose key's release is drawn.
const DICTATION: [Drawn; 3] = [
    (0, On::Press, "f5", 1, START),
    (1, On::Press, "f6", 2, END),
    (2, On::Release, "f6", 0, NOTHING),
];

// The plainest one, on which every start key is that isn't held: its release
// is drawn nowhere and keeps no box from running.
#[test]
fn a_start_and_an_end_whose_release_is_drawn_run() {
    assert_all_run(&DICTATION);
    assert!(runs_at(&DICTATION, "0 press f5", &[]));
    assert!(runs_at(&DICTATION, "1 press f6", &[("f5", false)]));
}

// What an editor that adds nothing leaves: the end as a person draws it first.
#[test]
fn an_end_into_rest_with_its_key_down_doesnt_run_nor_does_its_start() {
    let boxes = [DICTATION[0].clone(), (1, On::Press, "f6", 0, END)];
    let both = [
        lacks("0 press f5", &[], down_at_rest("f6", "1 press f6")),
        lacks("1 press f6", &[], down_at_rest("f6", "1 press f6")),
    ];
    assert_eq!(not_running(&boxes), both);
    assert!(!runs_at(&boxes, "0 press f5", &[]));
}

// Only the new way must stop, never the end both ways share.
#[test]
fn of_two_ways_into_one_state_only_the_one_that_comes_to_rest_runs() {
    let boxes = [&DICTATION[..], &[(1, On::Press, "f7", 2, END)]].concat();
    let missing = lacks("1 press f7", &[], release("f7", 2));
    assert_eq!(not_running(&boxes), [missing]);
    assert!(runs_at(&boxes, "1 press f6", &[]));
    assert!(runs_at(&boxes, "2 release f6", &[("f6", false)]));
}

// A ring of boxes has a way out of each state and still never ends.
#[test]
fn a_ring_of_states_is_no_way_to_rest() {
    let boxes = [
        DICTATION[0].clone(),
        (1, On::Press, "f7", 2, NOTHING),
        (2, On::Press, "f8", 1, NOTHING),
    ];
    let end = no_end(1, &[]);
    let start = not_running(&boxes);
    assert_eq!(start.len(), 3, "{start:?}");
    assert_eq!(start[0], lacks("0 press f5", &[], end));
}

// It stays in its state, so it must not count as a way on from there.
#[test]
fn a_box_that_does_nothing_is_no_way_out() {
    let boxes = [DICTATION[0].clone(), (1, On::Press, "f7", 1, NOTHING)];
    let end = no_end(1, &["f5"]);
    assert_eq!(not_running(&boxes), [lacks("0 press f5", &[], end)]);
}

// The one way out there is can't come: nobody ever pressed that key. What is
// missing is the release of the one that is down.
#[test]
fn the_release_of_a_key_never_pressed_is_no_way_out() {
    let boxes = [DICTATION[0].clone(), (1, On::Release, "f9", 0, END)];
    let expected = [
        lacks("0 press f5", &[], release("f5", 1)),
        lacks("1 release f9", &[], Lacks::NeverHappens),
    ];
    assert_eq!(not_running(&boxes), expected);
}

// The keys are right, the recording isn't: rest would go on listening.
#[test]
fn a_way_to_rest_that_leaves_the_recording_running_doesnt_run() {
    let boxes = [
        DICTATION[0].clone(),
        (1, On::Press, "f6", 2, NOTHING),
        DICTATION[2].clone(),
    ];
    let end = || no_end(2, &[]);
    let expected = [
        lacks("0 press f5", &[], end()),
        lacks("1 press f6", &[], end()),
        lacks("2 release f6", &["f6"], end()),
    ];
    assert_eq!(not_running(&boxes), expected);
}

// What there is still to draw: the release of the key that is down, whether
// the state has no box at all or one for the key the end had before.
#[test]
fn a_state_nothing_leads_on_from_lacks_the_release_of_the_key_down() {
    let missing = || release("f6", 2);
    let none = [&DICTATION[..2]].concat();
    let start = lacks("0 press f5", &[], missing());
    let end = lacks("1 press f6", &[], missing());
    assert_eq!(not_running(&none), [start.clone(), end.clone()]);
    let another = [&none[..], &[(2, On::Release, "f7", 0, NOTHING)]].concat();
    let never = lacks("2 release f7", &[], Lacks::NeverHappens);
    assert_eq!(not_running(&another), [start, end, never]);
}

// It has a way on, so no key is what it waits for.
#[test]
fn a_state_that_only_leads_back_into_itself_lacks_a_way_to_rest() {
    let back = [(2, On::Command, "toggle", 2, NOTHING)];
    let boxes = [&DICTATION[..2], &back].concat();
    let way = Lacks::WayToRest { state: 2 };
    assert_eq!(not_running(&boxes)[1], lacks("1 press f6", &[], way));
}

// One box is wrong by itself, wherever it leads; its neighbours go on.
#[test]
fn an_end_where_nothing_is_recorded_doesnt_run() {
    let at_rest = [
        (0, On::Press, "f7", 3, END),
        (3, On::Release, "f7", 0, NOTHING),
    ];
    let boxes = [&DICTATION[..], &at_rest].concat();
    let (action, need) = (Action::StopRecording, Need::ShownRecording);
    let recording = step(action, need, "0 press f7", Recorded::No);
    let nobody = lacks("3 release f7", &[], Lacks::NobodyComes);
    let start = lacks("0 press f7", &[], recording);
    assert_eq!(not_running(&boxes), [start, nobody]);
}

// A second start would drop what was said before it.
#[test]
fn a_start_where_a_recording_runs_doesnt_run() {
    let again = [(1, On::Press, "f7", 1, START)];
    let boxes = [&DICTATION[..], &again].concat();
    let (action, need) = (Action::StartRecording, Need::NoRecording);
    let runs = step(action, need, "1 press f7", Recorded::Shown);
    assert_eq!(not_running(&boxes), [lacks("1 press f7", &[], runs)]);
}

// The recording before it is over, so its action is right and where it leads
// isn't: the one it starts would go on.
#[test]
fn a_box_that_starts_the_instruction_into_rest_lacks_its_end() {
    let cut = &[
        Action::StopRecording,
        Action::Recognize,
        Action::StartInstruction,
    ];
    let boxes = [&DICTATION[..], &[(1, On::Press, "f7", 0, &cut[..])]].concat();
    let end = no_end(1, &[]);
    assert_eq!(not_running(&boxes), [lacks("1 press f7", &[], end)]);
}

// Behind a box that doesn't run nothing is said of keys: nobody comes there to
// have one down.
#[test]
fn nobody_comes_to_the_states_behind_a_box_that_doesnt_run() {
    let instruct = &[Action::StartInstruction][..];
    let boxes = [
        (0, On::Press, "f5", 1, START),
        (1, On::Press, "f6", 2, instruct),
        (2, On::Release, "f6", 3, NOTHING),
        (3, On::Press, "f7", 0, END),
    ];
    let (action, need) = (Action::StartInstruction, Need::Recognized);
    let end = || step(action.clone(), need.clone(), "1 press f6", Recorded::Shown);
    let expected = [
        lacks("0 press f5", &[], end()),
        lacks("1 press f6", &[], end()),
        lacks("2 release f6", &[], Lacks::NobodyComes),
        lacks("3 press f7", &[], Lacks::NobodyComes),
    ];
    assert_eq!(not_running(&boxes), expected);
}

// What an action needs the checks say; here: a box with one that lacks it
// doesn't run, and with it goes a start that has no other end.
#[test]
fn an_end_with_an_action_that_lacks_something_doesnt_run_nor_does_its_start() {
    use Action::{History, Insert, PostProcess, Recognize, StopRecording};
    let instruction = &[Action::StartInstruction][..];
    let cases: [(&[Action], &[Action], Action, Need); 6] = [
        // Taken out of the middle, off the end, and all but the first.
        (
            START,
            &[StopRecording, History, Insert],
            History,
            Need::Recognized,
        ),
        (
            START,
            &[StopRecording, Recognize, Insert],
            Insert,
            Need::History,
        ),
        (START, &[StopRecording], StopRecording, Need::Recognize),
        // It checks the names right after the recognition and nowhere else.
        (
            START,
            &[StopRecording, Action::CheckNames, History, Insert],
            Action::CheckNames,
            Need::Recognized,
        ),
        // Something the action itself lacks.
        (
            START,
            &[StopRecording, Recognize, History, Insert, Action::SendKey],
            Action::SendKey,
            Need::Key,
        ),
        // Its steps are whole, but for a text and not for an instruction.
        (
            instruction,
            &[StopRecording, Recognize, PostProcess, History, Insert],
            PostProcess,
            Need::TextRecording,
        ),
    ];
    for (start, end, action, need) in cases {
        let boxes = [
            (0, On::Press, "f5", 1, start),
            (1, On::Release, "f5", 0, end),
        ];
        let lacking = step(action, need, "1 release f5", Recorded::Shown);
        let expected = [
            lacks("0 press f5", &[], lacking.clone()),
            lacks("1 release f5", &["f5"], lacking),
        ];
        assert_eq!(not_running(&boxes), expected, "{end:?}");
    }
}

/// A key that is held for the recording, and an end by another one: both are
/// down after it, and go up in either order.
const TWO_DOWN: [Drawn; 7] = [
    (0, On::Press, "f5", 1, START),
    (1, On::Release, "f5", 0, END),
    (1, On::Press, "f6", 2, END),
    (2, On::Release, "f5", 3, NOTHING),
    (2, On::Release, "f6", 4, NOTHING),
    (3, On::Release, "f6", 0, NOTHING),
    (4, On::Release, "f5", 0, NOTHING),
];

// The two keys of one end, each of which may go up first.
#[test]
fn two_keys_down_run_where_either_may_go_up_first() {
    assert_all_run(&TWO_DOWN);
}

// No finger can be kept from going up first: where one of the two orders waits
// for ever, the way into it doesn't run, though the other order comes to rest.
#[test]
fn two_keys_down_dont_run_where_one_order_waits_for_ever() {
    let mut boxes = TWO_DOWN.to_vec();
    boxes.remove(4);
    let missing = lacks("1 press f6", &["f5"], release("f6", 2));
    // Nor does anyone come where both are down.
    let nobody = |name: &str, down: &[&str]| lacks(name, down, Lacks::NobodyComes);
    let behind = [
        nobody("2 release f5", &["f5"]),
        nobody("3 release f6", &["f6"]),
        nobody("4 release f5", &[]),
    ];
    assert_eq!(not_running(&boxes), [&[missing][..], &behind].concat());
    // The recording still ends as its own key goes up.
    assert!(runs_at(&boxes, "0 press f5", &[]));
    assert!(runs_at(&boxes, "1 release f5", &[("f5", false)]));
}

// Let go of early, the key would leave its recording running, whatever is
// drawn for the one who holds it.
#[test]
fn a_start_that_only_its_hold_time_leads_on_from_doesnt_run() {
    let held = [
        DICTATION[0].clone(),
        (1, On::Time, "f5", 3, NOTHING),
        (3, On::Release, "f5", 0, END),
    ];
    // Nobody comes behind it, so the boxes there run as little, right as they are.
    let missing = lacks("0 press f5", &[], release("f5", 1));
    let hold = lacks("1 time f5", &[], Lacks::NobodyComes);
    let end = lacks("3 release f5", &["f5"], Lacks::NobodyComes);
    assert_eq!(not_running(&held), [missing, hold, end]);
    // Beside another end a tap leaves a recording that one ends.
    let both = [&held[..], &DICTATION[1..]].concat();
    assert_all_run(&both);
}

// The hold begins the recording out of a state come to before. What is right
// behind the press that lacks its release runs as little as the press.
#[test]
fn nobody_comes_behind_a_press_without_its_release() {
    let boxes = [
        (0, On::Press, "f6", 1, NOTHING),
        (1, On::Release, "f6", 38, NOTHING),
        (38, On::Press, "f6", 2, NOTHING),
        (2, On::Release, "f6", 0, NOTHING),
        (38, On::Press, "f5", 62, NOTHING),
        (62, On::Time, "f5", 79, START),
        (79, On::Release, "f5", 38, END),
    ];
    let expected = [
        lacks("38 press f5", &[], release("f5", 62)),
        lacks("62 time f5", &[], Lacks::NobodyComes),
        lacks("79 release f5", &["f5"], Lacks::NobodyComes),
    ];
    assert_eq!(not_running(&boxes), expected);
    let come_to = Runnable::of(&flow(&boxes)).come_to.unwrap();
    assert_eq!(come_to, HashSet::from([0, 1, 38, 2]));
    assert_all_run(&[&boxes[..], &[(62, On::Release, "f5", 38, NOTHING)]].concat());
}

// Tapped, f5 drops what it recorded; what held it recorded, nothing ends. A way
// that drops a recording is no end of it, whoever began it.
#[test]
fn a_recording_that_can_only_be_dropped_doesnt_begin() {
    let held = [
        (0, On::Press, "f5", 1, START),
        (1, On::Release, "f5", 0, DISCARD),
        (1, On::Time, "f5", 3, NOTHING),
    ];
    let whole = [&held[..], &[(3, On::Release, "f5", 0, END)]].concat();
    assert_all_run(&whole);
    assert!(!runs_at(&held, "0 press f5", &[]));
    let end = no_end(3, &["f5"]);
    assert!(not_running(&held).contains(&lacks("0 press f5", &[], end)));
    let by_command = [
        (0, On::Command, "toggle", 1, START),
        (1, On::Command, "cancel", 0, DISCARD),
    ];
    assert!(!runs_at(&by_command, "0 command toggle", &[]));
    // Tapped, f5 records on until f6 ends it: only holding it leads nowhere.
    let on = [
        (0, On::Press, "f5", 1, START),
        (1, On::Release, "f5", 2, NOTHING),
        (1, On::Time, "f5", 3, NOTHING),
        (2, On::Press, "f6", 4, END),
        (4, On::Release, "f6", 0, NOTHING),
    ];
    assert!(runs_at(&on, "0 press f5", &[]));
    assert!(!runs_at(&on, "1 time f5", &[("f5", false)]));
}

/// Where nothing leads on from a running recording, the keys down there are
/// told, each of which could end it as it goes up: with that release drawn it
/// runs. One whose release is there already, and drops the recording, isn't.
#[test]
fn a_recording_without_an_end_tells_the_keys_that_are_down() {
    let start = (0, On::Press, "f5", 1, START);
    let lets_go = (1, On::Release, "f5", 0, END);
    for beside in [
        None,
        Some((1, On::Press, "f7", 1, NOTHING)),
        Some((1, On::Command, "toggle", 0, END)),
        Some((1, On::Time, "f5", 0, DISCARD)),
    ] {
        let mut boxes = vec![start.clone()];
        boxes.extend(beside.clone());
        let told = not_running(&boxes);
        let told = told.iter().find(|(name, ..)| name == "0 press f5");
        assert_eq!(told, Some(&lacks("0 press f5", &[], no_end(1, &["f5"]))));
        boxes.push(lets_go.clone());
        assert!(runs_at(&boxes, "0 press f5", &[]), "{beside:?}");
    }
    let drops = [start, (1, On::Release, "f5", 0, DISCARD)];
    assert_eq!(
        not_running(&drops)[0],
        lacks("0 press f5", &[], no_end(1, &[]))
    );
}

/// F9 leads a running recording on to where a command alone ends it: one a
/// key began lacks its end there, though one a command began has it.
#[test]
fn a_way_on_to_where_a_command_alone_ends_doesnt_run_for_a_key_s_recording() {
    let on = [
        (0, On::Command, "toggle", 1, START),
        (1, On::Press, "f9", 3, NOTHING),
        (3, On::Command, "toggle", 0, END),
    ];
    let boxes = [&DICTATION[..], &on].concat();
    let end = no_end(3, &["f9"]);
    assert_eq!(not_running(&boxes), [lacks("1 press f9", &[], end)]);
    assert!(!runs_at(&boxes, "1 press f9", &[]));
    assert_all_run(&on);
}

/// A recording a key holds or a command starts, and that either ends.
const BY_KEY_OR_COMMAND: [Drawn; 4] = [
    (0, On::Press, "f5", 1, START),
    (0, On::Command, "toggle", 1, START),
    (1, On::Release, "f5", 0, END),
    (1, On::Command, "toggle", 0, END),
];

// Whoever begins by a key has a hand on the keys and nothing else: a command
// ends for those who begin by one.
#[test]
fn a_recording_a_key_begins_runs_only_where_a_key_ends_it() {
    let by_command = [
        (0, On::Press, "f5", 1, START),
        (0, On::Command, "toggle", 1, START),
        (1, On::Command, "toggle", 0, END),
    ];
    let end = no_end(1, &["f5"]);
    assert_eq!(not_running(&by_command), [lacks("0 press f5", &[], end)]);
    assert!(!runs_at(&by_command, "0 press f5", &[]));
    assert!(runs_at(&by_command, "0 command toggle", &[]));
    assert!(runs_at(&by_command, "1 command toggle", &[]));
    let by_key_too = [&by_command[..], &DICTATION[1..]].concat();
    assert_all_run(&by_key_too);
    // A key that goes on to the instruction, and one that ends that.
    let cut = &[
        Action::StopRecording,
        Action::Recognize,
        Action::StartInstruction,
    ];
    let instructed = [
        (1, On::Press, "f7", 3, &cut[..]),
        (3, On::Press, "f6", 2, END),
        DICTATION[2].clone(),
    ];
    assert_all_run(&[&by_command[..], &instructed].concat());
}

// One box, two arrivals: with f5 still down its way ends at rest with f5 down.
#[test]
fn a_box_is_asked_for_by_the_keys_down_in_its_state() {
    let boxes = BY_KEY_OR_COMMAND;
    let missing = down_at_rest("f5", "1 command toggle");
    let missing = lacks("1 command toggle", &["f5"], missing);
    assert_eq!(not_running(&boxes), [missing]);
    assert!(runs_at(&boxes, "1 command toggle", &[]));
    assert!(!runs_at(&boxes, "1 command toggle", &[("f5", false)]));
}

// A key more than any way brings along must not take a dictation's boxes away.
#[test]
fn a_place_no_way_leads_to_is_asked_for_by_its_drawn_keys_and_else_runs() {
    let boxes = [
        (0, On::Press, "f5", 1, START),
        (1, On::Release, "f5", 0, END),
        (1, On::Press, "f6", 0, END),
        (0, On::Press, "f7", 3, NOTHING),
        (3, On::Release, "f7", 0, NOTHING),
    ];
    assert!(!runs_at(&boxes, "1 press f6", &[("f5", false)]));
    let more = [("f5", false), ("f7", false)];
    assert!(!runs_at(&boxes, "1 press f6", &more));
    assert!(!runs_at(&boxes, "1 press f6", &[("f5", true)]));
    assert!(runs_at(&boxes, "1 press f6", &[]));
    // Nor where nobody comes with that recording: what its steps lack counts.
    assert!(runs_during(
        &boxes,
        "1 press f6",
        &[],
        Recording::Instruction
    ));
    assert!(!runs_during(&boxes, "1 press f6", &[], Recording::None));
    assert!(!runs_during(&boxes, "0 press f5", &[], Recording::Text));
}

// What the run leaves out for good: a box that runs in one place stays, and so
// does one whose event can't come, which lacks nothing.
#[test]
fn a_box_runs_nowhere_only_where_it_lacks_something_in_every_place() {
    let somewhere = |boxes: &[Drawn], name: &str| {
        let workflow = flow(boxes);
        let exit = workflow.triggers().find(|exit| exit.id == name).unwrap();
        Runnable::of(&workflow).runs_somewhere(exit)
    };
    assert!(somewhere(&BY_KEY_OR_COMMAND, "1 command toggle"));
    let end = [DICTATION[0].clone(), (1, On::Press, "f6", 0, END)];
    assert!(!somewhere(&end, "1 press f6"));
    let never = [&DICTATION[..], &[(1, On::Release, "f9", 0, END)]].concat();
    assert!(somewhere(&never, "1 release f9"));
}

// By its order alone the box led elsewhere would stop another's: it comes to
// no end there, so it is the one that doesn't run, though it comes first.
#[test]
fn a_way_that_comes_to_no_end_stops_no_other_into_its_state() {
    let first = [(0, On::Press, "f7", 1, NOTHING)];
    let boxes = [&first[..], &DICTATION].concat();
    let (action, need) = (Action::StopRecording, Need::ShownRecording);
    // On the way of f5 one runs there.
    let recording = step(action, need, "1 press f6", Recorded::OnOtherWays);
    assert_eq!(not_running(&boxes)[0], lacks("0 press f7", &[], recording));
    assert!(runs_at(&boxes, "0 press f5", &[]));
}

// The way without a recording may take that box; the one with a recording may
// not, which would be cut off by a box that says nothing of it.
#[test]
fn a_box_to_rest_that_ends_no_recording_doesnt_run_during_one() {
    let without = [
        (0, On::Press, "f7", 1, NOTHING),
        (1, On::Press, "f8", 3, NOTHING),
        (3, On::Release, "f8", 0, NOTHING),
    ];
    let boxes = [&DICTATION[..], &without].concat();
    let (action, need) = (Action::StopRecording, Need::ShownRecording);
    let recording = step(action, need, "1 press f6", Recorded::OnOtherWays);
    let expected = [
        lacks("1 press f8", &[], no_end(3, &[])),
        lacks("1 press f6", &[], recording),
        lacks("3 release f8", &["f8"], no_end(3, &[])),
    ];
    assert_eq!(not_running(&boxes), expected);
    let runs =
        |name| [Recording::None, Recording::Text].map(|at| runs_during(&boxes, name, &[], at));
    assert_eq!(runs("1 press f8"), [true, false]);
    assert_eq!(runs("1 press f6"), [false, true]);
    assert!(runs_at(&boxes, "0 press f5", &[]) && runs_at(&boxes, "0 press f7", &[]));
}

// Both come to an end, each by the boxes that do something on its way.
#[test]
fn a_way_without_a_recording_into_a_state_with_one_runs_beside_it() {
    let other = [
        (0, On::Press, "f7", 1, NOTHING),
        (1, On::Command, "toggle", 0, NOTHING),
        (1, On::Press, "f8", 1, DISCARD),
    ];
    let boxes = [&DICTATION[..], &other].concat();
    let found = not_running(&boxes);
    let ids: Vec<&str> = found.iter().map(|(id, _, _)| id.as_str()).collect();
    for start in ["0 press f5", "0 press f7"] {
        assert!(!ids.contains(&start), "{start}: {found:?}");
    }
    assert!(runs_during(&boxes, "1 press f6", &[], Recording::Text));
    assert!(!runs_during(&boxes, "1 press f6", &[], Recording::None));
    assert!(runs_during(
        &boxes,
        "1 command toggle",
        &[],
        Recording::None
    ));
}
