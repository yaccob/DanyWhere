//! Stage 2: a key the input method caught for the text
//! (PROTOCOL.md, "Stage 2").

use super::*;

/// What went to the input method about texts and keys, without the
/// layout and the source to go back to.
fn exchanged(s: &Setup) -> Vec<String> {
    s.link
        .log()
        .into_iter()
        .filter(|line| {
            ["insert", "release", "catch"]
                .iter()
                .any(|kind| line.starts_with(kind))
        })
        .collect()
}

/// A recording's start with its end key armed for its hold, as the app
/// arms it (`InputMethod::catch_keys`): a caught key goes out only with
/// the text of the hold its catch was armed for.
fn recording_armed(s: &Setup) -> HoldId {
    let hold = s.im.begin(HoldKind::Recording);
    s.im.catch_keys(&[RETURN], 4000, Some(hold));
    hold
}

/// The line the fake link logs for arming one key.
const ARMED: &str = "catch 1 key(s) for 4000 ms";

#[test]
fn a_caught_key_takes_the_text_with_its_release_and_nothing_else_goes() {
    let s = ready();
    recording_armed(&s);
    s.link.caught_then(Ok(HeldAnswer::Released {
        client: Some("com.apple.TextEdit".into()),
    }));
    assert_eq!(
        s.im.insert("Hallo Welt", s.im.newest_hold()),
        Ok(Inserted {
            client: Some("com.apple.TextEdit".into())
        })
    );
    assert_eq!(
        exchanged(&s),
        vec![ARMED, "release Hallo Welt"],
        "no insert besides"
    );
    s.im.end();
}

#[test]
fn a_hold_that_ran_out_leaves_the_text_to_insert_alone() {
    let s = ready();
    s.im.begin(HoldKind::Recording);
    s.link.caught_then(Ok(HeldAnswer::TimedOut));
    assert!(s.im.insert("Hallo", s.im.newest_hold()).is_ok());
    assert_eq!(exchanged(&s), vec!["insert Hallo"]);
    s.im.end();
}

#[test]
fn a_release_that_found_no_hold_leaves_the_text_to_insert_alone() {
    let s = ready();
    recording_armed(&s);
    s.link.caught_then(Ok(HeldAnswer::NotHeld));
    assert!(s.im.insert("Hallo", s.im.newest_hold()).is_ok());
    assert_eq!(exchanged(&s), vec![ARMED, "release Hallo", "insert Hallo"]);
    s.im.end();
}

#[test]
fn a_text_that_didnt_go_in_with_its_key_isnt_inserted_again_there() {
    // The key was swallowed; the text goes as without the input method.
    let s = ready();
    recording_armed(&s);
    s.link
        .caught_then(Ok(HeldAnswer::InsertFailed("error".into())));
    assert_eq!(
        s.im.insert("Hallo", s.im.newest_hold()),
        Err(InsertFailure::Failed("error".into()))
    );
    assert_eq!(exchanged(&s), vec![ARMED, "release Hallo"]);
    s.im.end();
}

#[test]
fn a_release_without_an_answer_may_have_arrived() {
    for lost in [LinkError::Timeout, LinkError::Disconnected] {
        let s = ready();
        recording_armed(&s);
        s.link.caught_then(Err(lost));
        assert_eq!(
            s.im.insert("Hallo", s.im.newest_hold()),
            Err(InsertFailure::Unanswered)
        );
        assert_eq!(exchanged(&s), vec![ARMED, "release Hallo"]);
        s.im.end();
    }
}

#[test]
fn without_a_caught_key_the_text_goes_in_with_insert() {
    let s = ready();
    s.im.begin(HoldKind::Recording);
    s.im.catch_keys(
        &[CatchKey { code: 36, mods: 0 }],
        4000,
        Some(s.im.newest_hold()),
    );
    assert!(s.im.insert("Hallo", s.im.newest_hold()).is_ok());
    assert_eq!(
        exchanged(&s),
        vec!["catch 1 key(s) for 4000 ms", "insert Hallo"]
    );
    s.im.end();
}

#[test]
fn a_field_counts_only_with_a_link() {
    let s = ready();
    assert!(s.im.has_field());
    let s = setup(true, true, false);
    assert!(!s.im.has_field());
}

// --- the test builds' delay of a held key's text (measuring HOLD_MS) ---

#[test]
fn the_text_of_a_held_key_waits_the_test_builds_delay() {
    let s = setup_with(
        true,
        true,
        true,
        Timeouts {
            release_delay: Duration::from_millis(300),
            ..short()
        },
    );
    recording_armed(&s);
    s.link
        .caught_then(Ok(HeldAnswer::Released { client: None }));
    let started = Instant::now();
    assert!(s.im.insert("Hallo", s.im.newest_hold()).is_ok());
    assert!(started.elapsed() >= Duration::from_millis(300));
    assert_eq!(exchanged(&s), vec![ARMED, "release Hallo"]);
    // A text without a held key doesn't wait.
    let started = Instant::now();
    assert!(s.im.insert("Noch was", s.im.newest_hold()).is_ok());
    assert!(started.elapsed() < Duration::from_millis(300));
    s.im.end();
}

// --- whose text a caught key goes out with ---

const RETURN: CatchKey = CatchKey { code: 36, mods: 0 };

#[test]
fn a_caught_key_goes_out_with_its_own_recordings_text_only() {
    // Dictation 1 is still post-processed when dictation 2 ends with ↩,
    // whose key the input method holds; dictation 1's text comes first.
    let s = ready();
    let first = s.im.begin(HoldKind::Recording);
    s.im.catch_keys(&[RETURN], 4000, Some(s.im.newest_hold()));
    s.im.catch_keys(&[], 4000, None); // its recording ended
    let second = s.im.begin(HoldKind::Recording);
    s.im.catch_keys(&[RETURN], 4000, Some(s.im.newest_hold()));
    s.link
        .caught_then(Ok(HeldAnswer::Released { client: None }));
    assert!(s.im.insert("Eins", first).is_ok());
    assert!(s.im.insert("Zwei", second).is_ok());
    assert_eq!(
        exchanged(&s),
        vec![
            "catch 1 key(s) for 4000 ms",
            "catch 0 key(s) for 4000 ms",
            "catch 1 key(s) for 4000 ms",
            "insert Eins",
            "release Zwei",
        ]
    );
    s.im.end();
    s.im.end();
}

#[test]
fn paste_last_never_takes_a_recordings_caught_key() {
    let s = ready();
    let recording = s.im.begin(HoldKind::Recording);
    s.im.catch_keys(&[RETURN], 4000, Some(s.im.newest_hold()));
    s.link
        .caught_then(Ok(HeldAnswer::Released { client: None }));
    let paste_last = s.im.begin(HoldKind::Insertion);
    assert!(s.im.insert("Letzter", paste_last).is_ok());
    s.im.end();
    assert!(s.im.insert("Diktat", recording).is_ok());
    assert_eq!(
        exchanged(&s),
        vec![
            "catch 1 key(s) for 4000 ms",
            "insert Letzter",
            "release Diktat"
        ]
    );
    s.im.end();
}

#[test]
fn a_key_caught_in_a_recording_without_a_hold_goes_with_no_text() {
    // The earlier dictation's hold isn't the running recording's, and a
    // hold taken only right before the text isn't either: the key's hold
    // runs out, and both texts go in without it.
    let s = ready();
    let first = s.im.begin(HoldKind::Recording);
    s.im.catch_keys(&[RETURN], 4000, Some(s.im.newest_hold()));
    s.im.catch_keys(&[], 4000, None);
    s.im.catch_keys(&[RETURN], 4000, None); // a recording that took no hold
    s.link
        .caught_then(Ok(HeldAnswer::Released { client: None }));
    let late = s.im.begin(HoldKind::Insertion);
    assert!(s.im.insert("Eins", first).is_ok());
    assert!(s.im.insert("Zwei", late).is_ok());
    assert_eq!(
        exchanged(&s)[3..],
        ["insert Eins".to_string(), "insert Zwei".to_string()]
    );
    s.im.end();
    s.im.end();
}

#[test]
fn a_recordings_own_caught_key_still_parts_it_from_the_next_recording() {
    // Recording 1 ends with its own key, caught (a catch whose key came is
    // no longer armed, so its end disarms nothing); dictation 1 is still
    // post-processed when recording 2, which took no hold (its start
    // profile inserts another way), ends with ↩. That key isn't dictation
    // 1's: its text goes in without it.
    let s = ready();
    let first = s.im.begin(HoldKind::Recording);
    s.im.catch_keys(&[RETURN], 4000, Some(s.im.newest_hold()));
    s.link.caught_then(Ok(HeldAnswer::TimedOut));
    s.im.catch_keys(&[], 4000, None); // recording 1 ended
    s.im.catch_keys(&[RETURN], 4000, None); // recording 2, without a hold
    assert_eq!(s.link.armed(), None, "nothing armed without a hold");
    s.link
        .caught_then(Ok(HeldAnswer::Released { client: None }));
    assert!(s.im.insert("Eins", first).is_ok());
    let exchanged = exchanged(&s);
    assert!(
        !exchanged.contains(&"release Eins".to_string()),
        "recording 2's key went out with dictation 1's text: {exchanged:?}"
    );
    assert!(
        exchanged.contains(&"insert Eins".to_string()),
        "{exchanged:?}"
    );
    s.im.end();
}
