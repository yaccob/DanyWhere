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

#[test]
fn a_caught_key_takes_the_text_with_its_release_and_nothing_else_goes() {
    let s = ready();
    s.im.begin();
    s.link.caught_then(Ok(HeldAnswer::Released {
        client: Some("com.apple.TextEdit".into()),
    }));
    assert_eq!(
        s.im.insert("Hallo Welt"),
        Ok(Inserted {
            client: Some("com.apple.TextEdit".into())
        })
    );
    assert_eq!(
        exchanged(&s),
        vec!["release Hallo Welt"],
        "no insert besides"
    );
    s.im.end();
}

#[test]
fn a_hold_that_ran_out_leaves_the_text_to_insert_alone() {
    let s = ready();
    s.im.begin();
    s.link.caught_then(Ok(HeldAnswer::TimedOut));
    assert!(s.im.insert("Hallo").is_ok());
    assert_eq!(exchanged(&s), vec!["insert Hallo"]);
    s.im.end();
}

#[test]
fn a_release_that_found_no_hold_leaves_the_text_to_insert_alone() {
    let s = ready();
    s.im.begin();
    s.link.caught_then(Ok(HeldAnswer::NotHeld));
    assert!(s.im.insert("Hallo").is_ok());
    assert_eq!(exchanged(&s), vec!["release Hallo", "insert Hallo"]);
    s.im.end();
}

#[test]
fn a_text_that_didnt_go_in_with_its_key_isnt_inserted_again_there() {
    // The key was swallowed; the text goes as without the input method.
    let s = ready();
    s.im.begin();
    s.link
        .caught_then(Ok(HeldAnswer::InsertFailed("error".into())));
    assert_eq!(
        s.im.insert("Hallo"),
        Err(InsertFailure::Failed("error".into()))
    );
    assert_eq!(exchanged(&s), vec!["release Hallo"]);
    s.im.end();
}

#[test]
fn a_release_without_an_answer_may_have_arrived() {
    for lost in [LinkError::Timeout, LinkError::Disconnected] {
        let s = ready();
        s.im.begin();
        s.link.caught_then(Err(lost));
        assert_eq!(s.im.insert("Hallo"), Err(InsertFailure::Unanswered));
        assert_eq!(exchanged(&s), vec!["release Hallo"]);
        s.im.end();
    }
}

#[test]
fn without_a_caught_key_the_text_goes_in_with_insert() {
    let s = ready();
    s.im.begin();
    s.im.catch_keys(&[CatchKey { code: 36, mods: 0 }], 4000);
    assert!(s.im.insert("Hallo").is_ok());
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
    s.im.begin();
    s.link
        .caught_then(Ok(HeldAnswer::Released { client: None }));
    let started = Instant::now();
    assert!(s.im.insert("Hallo").is_ok());
    assert!(started.elapsed() >= Duration::from_millis(300));
    assert_eq!(exchanged(&s), vec!["release Hallo"]);
    // A text without a held key doesn't wait.
    let started = Instant::now();
    assert!(s.im.insert("Noch was").is_ok());
    assert!(started.elapsed() < Duration::from_millis(300));
    s.im.end();
}
