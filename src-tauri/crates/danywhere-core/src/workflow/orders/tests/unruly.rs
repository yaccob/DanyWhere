//! Cases found by reading the queue against itself: a cut that fails where
//! something else than a text was recorded, a cancel after a recording of no
//! workflow, and exits the rules forbid. The queue can't refuse those, so
//! what was spoken has to come through them all the same.

use super::*;

/// The actions of the steps of `order`.
fn does(order: &Order) -> Vec<Action> {
    let (Order::End { steps, .. } | Order::Cut { steps, .. }) = order else {
        panic!("an end or a cut, not {order:?}");
    };
    steps.iter().map(|step| step.action.clone()).collect()
}

/// A dictation whose text is still put in, cancelled there.
fn cancelled_while_put_in() -> (Orders, DictationNr) {
    let (mut orders, nr) = busy();
    orders.inserting(nr);
    orders.worked(nr);
    assert_eq!(orders.cancel(), found(false, false, false, true));
    (orders, nr)
}

#[test]
fn a_cancel_cuts_short_the_text_of_a_recording_of_no_workflow_too() {
    let (mut orders, first) = cancelled_while_put_in();
    let own = orders.at_work_from_outside();
    orders.inserting(own);
    orders.worked(own);
    assert_eq!(orders.cancel(), found(false, false, false, true));
    orders.inserted(first);
    orders.inserted(own);
    assert!(orders.is_quiet());
}

#[test]
fn a_cancel_cuts_short_the_text_before_a_cut_too() {
    let (mut orders, _) = cancelled_while_put_in();
    let (first, _) = started(&orders.take(start()));
    let mut does = END.to_vec();
    does.push(Action::StartRecording);
    let cut = orders.take(press("tab", &does));
    let [Order::Cut {
        goes_on_as: next, ..
    }] = cut[..]
    else {
        panic!("{cut:?}");
    };
    orders.inserting(first);
    orders.worked(first);
    orders.broke_off(next);
    assert_eq!(orders.cancel(), found(false, false, false, true));
}

/// A cancel means what shows: the text worked on, not the older one that is
/// put in beside it.
#[test]
fn a_cancel_leaves_an_older_text_alone_while_a_newer_one_is_worked_on() {
    let (mut orders, first) = busy();
    orders.inserting(first);
    orders.worked(first);
    started(&orders.take(press("x", &[Action::StartSecret])));
    orders.at_work_from_outside();
    assert_eq!(orders.cancel(), found(true, true, false, false));
}

#[test]
fn a_recording_that_was_not_cut_records_on_what_it_did() {
    for (first, kind) in [
        (Action::StartSecret, Secret),
        (Action::StartRecording, Text),
        (Action::StartInstruction, Instruction),
    ] {
        let mut orders = Orders::default();
        let (nr, _) = started(&orders.take(press("x", &[first])));
        orders.take(press("tab", &CUT));
        orders.not_cut(nr);
        assert_eq!(orders.recorder(), Recorder::Records(kind));
        orders.not_cut(nr);
        assert_eq!(orders.recorder(), Recorder::Records(kind), "told twice");
    }
    // Were it taken for a shown one, holding its key would show nothing.
    let mut orders = Orders::default();
    let (nr, _) = started(&orders.take(press("x", &[Action::StartSecret])));
    orders.take(press("tab", &CUT));
    orders.not_cut(nr);
    let held = orders.take(at(On::Time, Some("x"), &[Action::RevealRecording]));
    assert!(matches!(held[..], [Order::Reveal { nr: of, .. }] if of == nr));
}

/// The first text goes on: nothing is worked on, so its end is an end, and
/// the next start doesn't wait for ever.
#[test]
fn a_text_that_was_not_cut_from_the_next_one_goes_on_itself() {
    let mut orders = Orders::default();
    let (first, _) = started(&orders.take(start()));
    let mut does = END.to_vec();
    does.push(Action::StartRecording);
    orders.take(press("tab", &does));
    orders.not_cut(first);
    assert_eq!(orders.recorder(), Recorder::Records(Text));
    assert!(!orders.at_work());
    let ended = orders.take(end());
    assert!(matches!(ended[..], [Order::End { nr, .. }] if nr == first));
    orders.take(start());
    started(&orders.worked(first));
}

#[test]
fn an_exit_that_ends_a_recording_twice_keeps_its_text() {
    let mut orders = Orders::default();
    orders.take(start());
    let mut twice = vec![Action::StopRecording];
    twice.extend(END);
    let ended = orders.take(press("ctrl+space", &twice));
    assert_eq!(ended.len(), 1);
    assert_eq!(does(&ended[0]), END);

    // The instruction asked for in it is spoken into an open microphone.
    let mut orders = Orders::default();
    orders.take(start());
    let mut twice = vec![Action::StopRecording];
    twice.extend(CUT);
    let cut = orders.take(press("tab", &twice));
    assert_eq!(does(&cut[0]), CUT);
    assert_eq!(orders.recorder(), Recorder::Records(Instruction));
}

#[test]
fn what_stands_behind_the_start_of_a_cut_is_done_all_the_same() {
    let mut orders = Orders::default();
    orders.take(start());
    let late = [
        Action::StopRecording,
        Action::StartRecording,
        Action::Recognize,
        Action::History,
    ];
    let cut = orders.take(press("tab", &late));
    assert_eq!(cut.len(), 1);
    assert_eq!(does(&cut[0]), late);
}
