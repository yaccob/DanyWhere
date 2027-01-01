//! A key goes up while something is recorded, and its release would do more
//! than lead on from the state the recording began in: nobody carries that
//! out, and no state is left waiting for a key that is up.

use std::collections::HashSet;

use super::*;

/// A tap of F7 starts a recording, and so does holding it. F9 leads to 10,
/// where F7 does the same; F8 ends each recording, back in the state it was
/// started from.
fn tapped_or_held() -> Workflow {
    let start = || vec![Step::of(Action::StartRecording)];
    let of = |at: u32| {
        [
            exit("down", at, On::Press, Some("f7"), at + 1, vec![]),
            exit("tapped", at + 1, On::Release, Some("f7"), at + 3, start()),
            exit("held", at + 1, On::Time, Some("f7"), at + 2, start()),
            exit("up", at + 2, On::Release, Some("f7"), at + 3, vec![]),
            exit("ends", at + 3, On::Press, Some("f8"), at + 4, ending()),
            exit("ended", at + 4, On::Release, Some("f8"), at, vec![]),
        ]
        .map(|one| Exit {
            id: format!("{} {at}", one.id),
            ..one
        })
    };
    let mut exits = vec![
        exit("on", 0, On::Press, Some("f9"), 9, vec![]),
        exit("on up", 9, On::Release, Some("f9"), 10, vec![]),
        exit("off", 10, On::Press, Some("f9"), 15, vec![]),
        exit("off up", 15, On::Release, Some("f9"), 0, vec![]),
    ];
    exits.extend(of(0));
    exits.extend(of(10));
    workflow_of(exits)
}

fn run_of(workflow: &Workflow) -> Run {
    let mut run = Run::of(workflow);
    let runnable = Arc::new(Runnable::of(workflow));
    run.evaluator = run.evaluator.where_they_run(runnable);
    run
}

/// Where a run stands: its state, whether it records and the keys down.
fn stands(run: &Run) -> (u32, bool, Vec<&str>) {
    (run.place.state, run.place.records(), run.down())
}

/// `run` with F7 held until it records, and let go of.
fn held_and_let_go(run: &mut Run) {
    run.press("f7");
    run.hold("f7");
    assert!(run.place.records());
    run.release("f7");
    assert!(run.place.records(), "it records on");
}

/// `run` with F7 tapped, whose release begins the recording.
fn tapped(run: &mut Run) {
    run.press("f7");
    assert!(!run.place.records());
    run.release("f7");
    assert!(run.place.records());
}

/// Presses F7 until a run records, and lets go of it.
type Starts = fn(&mut Run);

/// The two ways F7 begins a recording it doesn't hold.
const STARTS: [(Starts, &str); 2] = [(held_and_let_go, "held"), (tapped, "tapped")];

#[test]
fn a_recording_dropped_after_its_key_went_up_leaves_no_key_dead() {
    let workflow = tapped_or_held();
    for at in [0, 10] {
        for dropped in [Happening::Cancel, Happening::Fail] {
            let mut run = run_of(&workflow);
            if at == 10 {
                run.press("f9");
                run.release("f9");
            }
            held_and_let_go(&mut run);
            let did = run.does(dropped.clone());
            assert_eq!(acts(&did), ["discard_recording"], "{at} {dropped:?}");
            assert_eq!(stands(&run), (at, false, vec![]), "{at} {dropped:?}");
            // The key starts again, by a tap and by holding it.
            run.press("f7");
            assert_eq!(run.release("f7").taken, [format!("tapped {at}")]);
            run.does(dropped.clone());
            held_and_let_go(&mut run);
        }
    }
}

/// Down again meanwhile the key brings no state back whose release would begin
/// the next recording: cancelled, and the key let go of, nothing is recorded.
#[test]
fn a_key_down_again_meanwhile_begins_nothing_after_a_cancel() {
    let mut run = run_of(&tapped_or_held());
    held_and_let_go(&mut run);
    assert_eq!(run.evaluator.keys_of_the_origin(&run.place).count(), 0);
    let again = run.press("f7");
    assert!(again.to_app && again.taken.is_empty());
    run.does(Happening::Cancel);
    let up = run.release("f7");
    assert_eq!((acts(&up), stands(&run)), (vec![], (0, false, vec![])));
    assert_eq!(run.press("f7").taken, ["down 0"]);
}

/// What the release does makes no difference, nor does another key that is
/// still down: the last state without a recording had none down.
#[test]
fn a_release_that_presses_a_key_leaves_no_key_dead_either() {
    let start = || vec![Step::of(Action::StartRecording)];
    let enter = || vec![Step::with_key(Action::SendKey, "return")];
    let workflow = workflow_of(vec![
        exit("a", 0, On::Press, Some("f5"), 1, vec![]),
        exit("a up", 1, On::Release, Some("f5"), 0, vec![]),
        exit("b", 1, On::Press, Some("f6"), 2, vec![]),
        exit("b up", 2, On::Release, Some("f6"), 1, enter()),
        exit("starts", 2, On::Press, Some("f8"), 3, start()),
        exit("ends", 3, On::Press, Some("f8"), 0, ending()),
    ]);
    let mut run = Run::of(&workflow);
    for keys in ["f5", "f6", "f8"] {
        run.press(keys);
    }
    run.release("f8");
    run.release("f6");
    let cancelled = run.does(Happening::Cancel);
    assert_eq!(acts(&cancelled), ["discard_recording"], "no key is pressed");
    assert_eq!(cancelled.let_go, ["f5"]);
    assert_eq!(stands(&run), (0, false, vec![]));
    assert_eq!(run.press("f5").taken, ["a"]);
}

/// An exit that ends the recording in a state that waits for the key goes on
/// from there in the same way.
#[test]
fn an_end_in_a_state_that_waits_for_a_key_that_is_up_leaves_no_key_dead() {
    let mut workflow = tapped_or_held();
    let ends = workflow.exits.iter_mut().find(|exit| exit.id == "ends 0");
    ends.unwrap().to = 1;
    let mut run = Run::of(&workflow);
    held_and_let_go(&mut run);
    let ended = run.press("f8");
    assert_eq!(ended.taken, ["ends 0"]);
    assert_eq!(ended.acts.len(), ending().len(), "nothing gets lost");
    assert_eq!(ended.let_go, ["f8"]);
    assert_eq!(stands(&run), (0, false, vec![]));
    assert_eq!(run.press("f7").taken, ["down 0"]);
}

/// While F9 is down, a tap of F7 starts a recording, and so does holding it;
/// F8 ends each, back in the state that lasts while F9 is down. Pressed there,
/// F9 leads on too: without a way on nothing would run that ends there.
fn ends_beside_a_key_down() -> Workflow {
    let start = || vec![Step::of(Action::StartRecording)];
    workflow_of(vec![
        exit("beside", 0, On::Press, Some("f9"), 1, vec![]),
        exit("alone", 1, On::Release, Some("f9"), 0, vec![]),
        exit("down", 1, On::Press, Some("f7"), 2, vec![]),
        exit("tapped", 2, On::Release, Some("f7"), 3, start()),
        exit("held", 2, On::Time, Some("f7"), 3, start()),
        exit("ends", 3, On::Press, Some("f8"), 1, ending()),
        exit("off", 1, On::Press, Some("f9"), 4, vec![]),
        exit("off up", 4, On::Release, Some("f9"), 0, vec![]),
    ])
}

/// The key of the recording goes up first, one that was down before it second:
/// a state that lasts while that one is down is left for it all the same,
/// whether the hold time or the release began the recording.
#[test]
fn an_end_beside_a_key_that_went_up_second_leads_on_by_its_release() {
    for (starts, began) in STARTS {
        let mut run = run_of(&ends_beside_a_key_down());
        for second_is_up in [true, false] {
            run.press("f9");
            starts(&mut run);
            if second_is_up {
                run.release("f9");
            }
            let ended = run.press("f8");
            assert_eq!(ended.taken, ["ends"]);
            assert_eq!(ended.acts.len(), ending().len(), "nothing gets lost");
            run.release("f8");
            if !second_is_up {
                assert_eq!(stands(&run), (1, false, vec!["f9"]), "it is still down");
                assert_eq!(run.release("f9").taken, ["alone"]);
            }
            assert_eq!(
                stands(&run),
                (0, false, vec![]),
                "{began}, up meanwhile: {second_is_up}"
            );
        }
        assert_eq!(run.press("f9").taken, ["beside"]);
    }
}

/// Cancelled meanwhile, a key still down is let go of: the state that comes
/// back had none down, so nothing there begins by itself as time passes.
#[test]
fn a_key_still_down_begins_nothing_after_a_cancel() {
    let mut workflow = ends_beside_a_key_down();
    let start = vec![Step::of(Action::StartRecording)];
    let by_itself = exit("by itself", 0, On::Time, Some("f9"), 3, start);
    workflow.exits.push(by_itself);
    for (starts, began) in STARTS {
        let mut run = Run::of(&workflow);
        run.press("f9");
        starts(&mut run);
        let cancelled = run.does(Happening::Cancel);
        assert_eq!(
            (&*cancelled.let_go, cancelled.next_hold),
            (&["f9".to_string()][..], None),
            "{began}"
        );
        run.now_ms += 1_000;
        assert_eq!(run.does(Happening::TimePassed).acts, [], "{began}");
        assert_eq!(stands(&run), (0, false, vec![]), "{began}");
    }
}

/// The same whether the key goes up during the recording or, nothing
/// recorded, while another profile's keys apply.
#[test]
fn a_release_during_a_recording_leads_where_one_in_another_profile_does() {
    let mut run = run_of(&tapped_or_held());
    run.press("f7");
    let elsewhere = run.evaluator.leads_on(&run.place, "f7", 1_010);
    run.hold("f7");
    run.release("f7");
    run.does(Happening::Cancel);
    assert_eq!(run.place, elsewhere);
}

/// Whatever the order of the keys, the hold times, a cancel and a change of
/// the profile: nothing recorded and every key up, the workflow is in a state
/// a key leads on from. Also where the tap only presses a key.
#[test]
fn no_order_of_the_keys_leaves_a_state_waiting_for_one_that_is_up() {
    let mut presses = tapped_or_held();
    for exit in &mut presses.exits {
        if let Some(at) = exit.id.strip_prefix("tapped ") {
            exit.steps = vec![Step::with_key(Action::SendKey, "return")];
            exit.to = at.parse().unwrap();
        }
    }
    for workflow in [tapped_or_held(), presses] {
        let evaluator = run_of(&workflow).evaluator;
        let mut known = HashSet::from([Place::rest()]);
        let mut open = vec![Place::rest()];
        while let Some(place) = open.pop() {
            let mut next = Vec::new();
            for keys in ["f7", "f8", "f9"].map(str::to_string) {
                let is_down = place.down.iter().any(|down| down.keys == keys);
                if is_down && !place.records() {
                    next.push(evaluator.leads_on(&place, &keys, 0));
                }
                let events = match is_down {
                    true => vec![Happening::Hold(keys.clone()), Happening::Release(keys)],
                    false => vec![Happening::Press(keys)],
                };
                for event in events.iter().chain([&Happening::Cancel]) {
                    next.push(evaluator.step(&place, event, 0).place);
                }
            }
            for next in next {
                let waits = !next.records() && next.down.is_empty() && next.state % 10 != 0;
                assert!(!waits, "{place:?} leads to {next:?}");
                if known.insert(next.clone()) {
                    open.push(next);
                }
            }
        }
        assert!(known.len() > 10, "{}", known.len());
    }
}
