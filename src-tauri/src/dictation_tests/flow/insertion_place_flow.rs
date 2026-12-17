//! DanyWhere: the log's line before a dictation's text goes in (user,
//! 2026-12-16): which application was in front, by its identifier, and
//! whether a text field had the focus, yes, no or not known; nothing of the
//! text, the field or a window title. The line's words are the core's
//! (`insertion_place`'s tests); here, that the flow asks for the place right
//! before the text goes in, and only then. Its log line isn't read here:
//! three tests of this binary install loggers of their own, and only the
//! first one counts.

use super::*;

/// The events of a dictation of "hello" with `access`, and when the place
/// was asked: how many of the events had come by then.
fn dictation(access: Access) -> (Vec<Event>, Vec<usize>) {
    let ports = FakePorts::new(access.script(Script::default()));
    finish(
        &ports,
        snapshot_with(access.settings(get_default_settings())),
    );
    (ports.take_events(), ports.places_asked())
}

#[test]
fn the_place_is_asked_once_right_before_the_text_is_pasted() {
    let (events, asked) = dictation(Access::With);
    let paste = events
        .iter()
        .position(|event| matches!(event, Event::Paste { .. }))
        .expect("pasted");
    assert_eq!(asked.len(), 1, "{asked:?}: {events:#?}");
    assert!(
        asked[0] <= paste,
        "asked before the paste: {asked:?}, {events:#?}"
    );
}

/// A text that only waits (for the service, or on the clipboard) doesn't
/// go into a field now: nothing is asked, no line.
#[test]
fn a_text_that_waits_asks_for_no_place() {
    for access in [Access::WithoutForService, Access::WithoutOnClipboard] {
        let (_, asked) = dictation(access);
        assert_eq!(asked, Vec::<usize>::new(), "{access:?}");
    }
}
