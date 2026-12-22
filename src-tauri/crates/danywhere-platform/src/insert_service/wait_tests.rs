//! A service call waits for its dictation in the slot its caller hands
//! over: the app keeps one, and two slots never hand each other a text.

use super::*;

#[test]
fn a_text_goes_only_to_the_call_waiting_in_its_slot() {
    let (mine, other) = (WaitSlot::new(), WaitSlot::new());
    assert!(begin_waiting_call(&mine));
    assert!(call_waiting(&mine));
    assert!(!call_waiting(&other), "nobody waits there");
    assert!(!deliver_to_waiting_call(&other, "for nobody"));
    assert!(deliver_to_waiting_call(&mine, "the dictation"));
    assert_eq!(
        next_waiting_call_step(&mine, true, false),
        WaitStep::Insert("the dictation".to_string())
    );
    assert_eq!(
        next_waiting_call_step(&other, false, false),
        WaitStep::EndedWithoutText
    );
}

#[test]
fn a_call_waiting_in_one_slot_keeps_no_other_from_waiting() {
    let (mine, other) = (WaitSlot::new(), WaitSlot::new());
    assert!(begin_waiting_call(&mine));
    assert!(begin_waiting_call(&other));
    assert!(!begin_waiting_call(&mine), "one call at a time per slot");
}
