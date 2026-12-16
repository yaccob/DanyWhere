//! A key DanyWhere sends after a dictation's text (`own_keys`) never ends,
//! cancels or instructs the next recording, which may have begun while
//! that text still went in; the person's own press of the same key does.
//! Run on the real coordinator thread with the fake executor of
//! `tests.rs`; each edge goes through [`OwnKeys::is_own`] first, as the
//! app's shortcut handler sends it (`shortcut::handler`).

use super::*;
use crate::append_text::AppendKey;
use crate::own_keys::{Edge, OwnKeys, RETURN_WITHIN};

const SEND: &str = "send";
const INSTRUCT: &str = "instruct";

fn send() -> EndChoice {
    EndChoice::Key(SEND.into())
}

/// What a shortcut with `combination` is: an end shortcut, the cancel
/// shortcut or an instruction shortcut.
#[derive(Clone, Copy)]
enum Shortcut {
    End,
    Cancel,
    Instruction,
}

/// A press and release of `shortcut`'s `combination`, as the app's
/// handler hands them on: an edge DanyWhere sent itself goes nowhere.
fn pressed(run: &Running, own: &OwnKeys, shortcut: Shortcut, combination: &str) {
    for (edge, is_pressed) in [(Edge::Down, true), (Edge::Up, false)] {
        if own.is_own(combination, edge, Instant::now()) {
            continue;
        }
        match shortcut {
            Shortcut::End if is_pressed => run.coordinator.finish_with_end_key(SEND),
            Shortcut::Cancel if is_pressed => run.coordinator.cancel(),
            Shortcut::Instruction => run.coordinator.send_instruction_key(
                INSTRUCT,
                is_pressed,
                Duration::from_millis(400),
                Instant::now(),
            ),
            Shortcut::End | Shortcut::Cancel => {}
        }
    }
}

/// Dictation A ended with its end shortcut and its paste thread puts its
/// text in; dictation B was started meanwhile and records.
fn b_records_while_a_goes_in() -> Running {
    let run = running(&[(TRANSCRIBE, SEND)], &[]);
    run.toggle_press();
    assert_eq!(run.next(4), locked_start(), "A records");
    run.coordinator.finish_with_end_key(SEND);
    assert_eq!(run.next(3), stopped(send(), true), "A ended");
    run.coordinator.inserting();
    run.flow_finished();
    std::thread::sleep(AFTER_DEBOUNCE);
    run.toggle_press();
    assert_eq!(run.next(4), locked_start(), "B records");
    run
}

/// A's paste thread sends `key` after A's text, now.
fn a_sends(own: &OwnKeys, key: AppendKey) {
    own.sending(key).went_out(Instant::now());
}

/// B goes on recording: nothing was stopped, cancelled or cut.
fn b_goes_on(run: &Running, what: &str) {
    assert_eq!(run.next(0), vec![], "{what}: B goes on recording");
    assert!(run.cancellings().is_empty(), "{what}: nothing cancelled");
    assert!(
        matches!(run.settled_phase(), DictationPhase::Recording { .. }),
        "{what}: B records"
    );
}

#[test]
fn the_auto_submit_enter_of_dictation_a_does_not_end_dictation_b() {
    let own = OwnKeys::new();
    let run = b_records_while_a_goes_in();
    a_sends(&own, AppendKey::Enter);
    pressed(&run, &own, Shortcut::End, "enter");
    b_goes_on(&run, "A's Enter");
    run.coordinator.inserted();
}

/// Every key an end shortcut can send, as both backends name its
/// combination.
const KEYS: [(AppendKey, &[&str]); 5] = [
    (AppendKey::Enter, &["enter", "Enter"]),
    (AppendKey::ShiftEnter, &["shift+enter", "shift+Enter"]),
    (AppendKey::CtrlEnter, &["ctrl+enter", "control+Enter"]),
    (AppendKey::CmdEnter, &["command+enter", "super+Enter"]),
    (AppendKey::Tab, &["tab", "Tab"]),
];

#[test]
fn no_key_dictation_a_sends_ends_dictation_b() {
    for (key, combinations) in KEYS {
        for combination in combinations {
            let own = OwnKeys::new();
            let run = b_records_while_a_goes_in();
            a_sends(&own, key);
            pressed(&run, &own, Shortcut::End, combination);
            b_goes_on(&run, &format!("{key:?} on an end shortcut {combination}"));
        }
    }
}

#[test]
fn no_key_dictation_a_sends_cancels_dictation_b() {
    for (key, combinations) in KEYS {
        let combination = combinations[0];
        let own = OwnKeys::new();
        let run = b_records_while_a_goes_in();
        a_sends(&own, key);
        pressed(&run, &own, Shortcut::Cancel, combination);
        b_goes_on(&run, &format!("{key:?} on the cancel shortcut"));
    }
}

#[test]
fn no_key_dictation_a_sends_instructs_dictation_b() {
    for (key, combinations) in KEYS {
        let combination = combinations[0];
        let own = OwnKeys::new();
        let run = b_records_while_a_goes_in();
        a_sends(&own, key);
        pressed(&run, &own, Shortcut::Instruction, combination);
        b_goes_on(&run, &format!("{key:?} on an instruction shortcut"));
    }
}

#[test]
fn the_persons_enter_right_after_dictation_as_ends_dictation_b() {
    let own = OwnKeys::new();
    let run = b_records_while_a_goes_in();
    a_sends(&own, AppendKey::Enter);
    pressed(&run, &own, Shortcut::End, "enter");
    pressed(&run, &own, Shortcut::End, "enter");
    assert_eq!(
        run.next(3),
        stopped(send(), true),
        "the second Enter is the person's"
    );
}

#[test]
fn the_persons_tab_right_after_dictation_as_tab_cancels_dictation_b() {
    let own = OwnKeys::new();
    let run = b_records_while_a_goes_in();
    a_sends(&own, AppendKey::Tab);
    pressed(&run, &own, Shortcut::Cancel, "tab");
    pressed(&run, &own, Shortcut::Cancel, "tab");
    let did = run.next(1);
    assert!(
        did.contains(&Did::Phase(RecordingPhase::Cancelled)),
        "{did:?}"
    );
}

#[test]
fn a_key_that_never_came_back_does_not_swallow_the_persons_enter_later() {
    let own = OwnKeys::new();
    let run = b_records_while_a_goes_in();
    // A's Enter went out, and no shortcut heard it.
    a_sends(&own, AppendKey::Enter);
    std::thread::sleep(RETURN_WITHIN + Duration::from_millis(50));
    pressed(&run, &own, Shortcut::End, "enter");
    assert_eq!(run.next(3), stopped(send(), true), "the person's Enter");
}

#[test]
fn without_a_key_sent_an_end_shortcut_ends_as_before() {
    let own = OwnKeys::new();
    let run = b_records_while_a_goes_in();
    pressed(&run, &own, Shortcut::End, "enter");
    assert_eq!(run.next(3), stopped(send(), true));
}
