//! DanyWhere: a dictation whose paste failed says so (`PasteFailed`), and
//! offers "Report a Problem" only where DanyWhere's own way of pressing
//! keys broke (`InsertError::ours`), not where the system, a typing tool or
//! the field refused the text, which the person can put right.

use super::*;
use danywhere_core::insertion::InsertError;
use danywhere_core::notices::{NoticeCause, NoticeOrigin};

fn paste_failing_with(error: InsertError) -> Vec<Event> {
    let ports = FakePorts::new(Script {
        paste: Err(error),
        ..Script::default()
    });
    finish(&ports, snapshot_with(get_default_settings()));
    noticed(&ports.take_events())
}

#[test]
fn a_paste_the_system_refused_is_the_person_s_one_our_keys_broke_ours() {
    let refused = paste_failing_with("Enigo state not initialized".into());
    let theirs = notice(NoticeCode::PasteFailed);
    assert_eq!(theirs.cause, NoticeCause::Person);
    assert_eq!(
        refused,
        vec![
            Event::Raise(theirs),
            Event::Complete(TranscriptionOutcome::Failed, SAMPLES),
        ]
    );

    let broke = paste_failing_with(InsertError::ours(
        "1 key not sent: Main thread dropped the input request",
    ));
    let ours = notice(NoticeCode::PasteFailed).with_origin(NoticeOrigin::KeysInside);
    assert_eq!(ours.cause, NoticeCause::App);
    assert_eq!(
        broke,
        vec![
            Event::Raise(ours),
            Event::Complete(TranscriptionOutcome::Failed, SAMPLES),
        ]
    );
}

/// Cancelled while its text waited for a key the person held: it ends as a
/// dictation cancelled before its paste, without a sound or a notice, and
/// History keeps its entry.
#[test]
fn a_dictation_cancelled_while_its_text_waited_ends_as_one_cancelled_before_its_paste() {
    let ports = FakePorts::new(Script {
        cancel_at: Some(CancelAt::Pasting),
        paste: Ok(PasteOutcome::Cancelled),
        ..Script::default()
    });
    finish(&ports, snapshot_with(get_default_settings()));
    let events = ports.take_events();
    let paste = events
        .iter()
        .position(|event| matches!(event, Event::Paste { .. }))
        .expect("a paste");
    assert_eq!(
        events[paste + 1..],
        [Event::Overlay(Overlay::Hide), Event::Finished]
    );
    assert_eq!(ports.entries().len(), 1);
}
