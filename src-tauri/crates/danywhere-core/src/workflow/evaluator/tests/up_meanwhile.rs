//! A key goes up while something is recorded, and its release would do more
//! than lead on from the state the recording began in: nobody carries that
//! out, and no state is left waiting for a key that is up.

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
