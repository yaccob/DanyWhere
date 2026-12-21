//! When DanyWhere notes what it wrote on PRIMARY (point 4: a press while a
//! dictation is being written, or the selection emptied, never takes the
//! dictation), and what a put-back is noted as (point 2). The writes are
//! stand-ins, so these run without a display.

use danywhere_core::selection_request::primary::{Owner, OwnerProcess, Written};

use danywhere_core::selection_request::primary::PrimaryRead;

use super::{hash_of, holds_of, settled, Holds, PrimarySelection, SavedPrimary};
use crate::selected_text::OwnWindowSelection;

fn saved(text: &str, marked: bool) -> SavedPrimary {
    SavedPrimary {
        text: text.into(),
        owner: Owner {
            process: OwnerProcess::Other,
            app_name: Some("Kate".into()),
            ..Owner::default()
        },
        marked,
    }
}

// Point 4: noted before it is written, so a press while the write runs
// finds it DanyWhere's.
#[test]
fn a_dictation_is_noted_before_it_is_written() {
    let primary = PrimarySelection::default();
    let mut while_writing = None;
    primary
        .write_with("note test: dictation 1", |text| {
            while_writing = Some(primary.written(text));
            Ok(())
        })
        .unwrap();
    assert_eq!(while_writing, Some(Written::Dictation));
    assert_eq!(
        primary.written("note test: dictation 1"),
        Written::Dictation
    );
}

#[test]
fn a_dictation_that_could_not_be_written_leaves_the_note_as_it_was() {
    let primary = PrimarySelection::default();
    primary
        .write_with("note test: dictation 2", |_| Ok(()))
        .unwrap();
    let _ = primary.write_with("note test: dictation 3", |_| Err("refused".into()));
    assert_eq!(primary.written("note test: dictation 3"), Written::Not);
    assert_eq!(
        primary.written("note test: dictation 2"),
        Written::Dictation
    );
}

// Point 4: emptying takes the note off only once it worked.
#[test]
fn the_note_stays_while_the_selection_is_emptied_and_where_that_fails() {
    let primary = PrimarySelection::default();
    primary
        .write_with("note test: dictation 4", |_| Ok(()))
        .unwrap();
    let mut while_emptying = None;
    let _ = primary.clear(|| {
        while_emptying = Some(primary.written("note test: dictation 4"));
        Err("no".into())
    });
    assert_eq!(while_emptying, Some(Written::Dictation));
    assert_eq!(
        primary.written("note test: dictation 4"),
        Written::Dictation
    );
    primary.clear(|| Ok(())).unwrap();
    assert_eq!(primary.written("note test: dictation 4"), Written::Not);
}

// Point 2: what is put back is the person's, with its owner, and the
// dictation is noted until it is there.
#[test]
fn a_put_back_is_the_persons_selection_and_ends_the_dictations_note() {
    let primary = PrimarySelection::default();
    primary
        .write_with("note test: dictation 5", |_| Ok(()))
        .unwrap();
    let mut while_putting_back = None;
    primary
        .put_back(saved("note test: Text A", false), |text| {
            while_putting_back = Some((
                primary.written("note test: dictation 5"),
                primary.written(text),
            ));
            Ok(())
        })
        .unwrap();
    let person = saved("x", false).owner;
    assert_eq!(
        while_putting_back,
        Some((Written::Dictation, Written::PutBack(person.clone())))
    );
    assert_eq!(
        primary.written("note test: Text A"),
        Written::PutBack(person)
    );
    assert_eq!(primary.written("note test: dictation 5"), Written::Not);
}

#[test]
fn a_put_back_that_fails_keeps_the_dictation_noted() {
    let primary = PrimarySelection::default();
    primary
        .write_with("note test: dictation 6", |_| Ok(()))
        .unwrap();
    let _ = primary.put_back(saved("note test: Text B", false), |_| Err("no".into()));
    assert_eq!(
        primary.written("note test: dictation 6"),
        Written::Dictation
    );
    assert_eq!(primary.written("note test: Text B"), Written::Not);
}

// Point 1: a password put back stays marked.
#[test]
fn a_password_put_back_is_noted_as_marked() {
    let primary = PrimarySelection::default();
    primary
        .put_back(saved("note test: hunter2", true), |_| Ok(()))
        .unwrap();
    assert_eq!(
        primary.written("note test: hunter2"),
        Written::PutBackMarked
    );
}

fn kate() -> Owner {
    saved("x", false).owner
}

fn unknown() -> Owner {
    Owner::default()
}

fn danywhere() -> Owner {
    Owner {
        process: OwnerProcess::DanyWhere,
        ..Owner::default()
    }
}

// The next dictation finds DanyWhere holding what it put back: saved with
// the owner and the mark it had when it was saved first.
#[test]
fn what_was_put_back_is_saved_again_as_it_was_first() {
    let primary = PrimarySelection::default();
    primary
        .put_back(saved("note test: Text C", false), |_| Ok(()))
        .unwrap();
    for owner in [danywhere(), unknown()] {
        assert_eq!(
            settled("note test: Text C".into(), owner, false, &primary.wrote()),
            Some(saved("note test: Text C", false))
        );
    }
    primary
        .put_back(saved("note test: hunter3", true), |_| Ok(()))
        .unwrap();
    assert_eq!(
        settled(
            "note test: hunter3".into(),
            unknown(),
            false,
            &primary.wrote()
        ),
        Some(saved("note test: hunter3", true))
    );
}

// Another program's selection is saved as it is read, whatever was noted;
// the dictation itself is no selection of the person's.
#[test]
fn another_programs_selection_is_saved_as_read_and_the_dictation_not_at_all() {
    let primary = PrimarySelection::default();
    primary
        .put_back(saved("note test: Text D", true), |_| Ok(()))
        .unwrap();
    let other = Owner {
        process: OwnerProcess::Other,
        app_name: Some("Firefox".into()),
        ..Owner::default()
    };
    assert_eq!(
        settled(
            "note test: Text D".into(),
            other.clone(),
            false,
            &primary.wrote()
        ),
        Some(SavedPrimary {
            text: "note test: Text D".into(),
            owner: other,
            marked: false,
        })
    );
    primary
        .write_with("note test: dictation 7", |_| Ok(()))
        .unwrap();
    assert_eq!(
        settled(
            "note test: dictation 7".into(),
            danywhere(),
            false,
            &primary.wrote()
        ),
        None
    );
    assert_eq!(
        settled(
            "note test: Text E".into(),
            unknown(),
            true,
            &primary.wrote()
        ),
        Some(SavedPrimary {
            text: "note test: Text E".into(),
            owner: unknown(),
            marked: true,
        })
    );
}

/// What a put-back wrote: its text and whether with the mark.
type Writes = std::cell::RefCell<Vec<(String, bool)>>;

fn restored(
    primary: &PrimarySelection,
    saved_text: Option<SavedPrimary>,
    holds: Holds,
    write_fails: bool,
) -> (Vec<(String, bool)>, bool) {
    restored_as(primary, saved_text, &[holds], write_fails)
}

/// As [`restored`], with what PRIMARY holds at each look, in order (the
/// last answer again for every look after).
fn restored_as(
    primary: &PrimarySelection,
    saved_text: Option<SavedPrimary>,
    holds: &[Holds],
    write_fails: bool,
) -> (Vec<(String, bool)>, bool) {
    let writes = Writes::default();
    let emptied = std::cell::Cell::new(false);
    let looks = std::cell::Cell::new(0);
    primary.restore_with(
        saved_text,
        || {
            let look = looks.get();
            looks.set(look + 1);
            holds[look.min(holds.len() - 1)]
        },
        |text, marked| {
            writes.borrow_mut().push((text.to_string(), marked));
            if write_fails {
                Err("refused".into())
            } else {
                Ok(())
            }
        },
        || {
            emptied.set(true);
            Ok(())
        },
    );
    (writes.into_inner(), emptied.get())
}

// Put back only where PRIMARY still holds the dictation; a selection made
// since stays, and the notes go with the dictation.
#[test]
fn a_selection_made_since_the_dictation_is_left_as_it_is() {
    let primary = PrimarySelection::default();
    primary
        .write_with("note test: dictation 8", |_| Ok(()))
        .unwrap();
    assert_eq!(
        restored(
            &primary,
            Some(saved("note test: Text F", false)),
            Holds::Other,
            false
        ),
        (vec![], false)
    );
    assert_eq!(primary.written("note test: dictation 8"), Written::Not);
    assert_eq!(
        restored(&primary, None, Holds::Other, false),
        (vec![], false)
    );

    // Where it can't be told, it is put back as it always was: only a
    // selection known to be another one stays.
    primary
        .write_with("note test: dictation 9", |_| Ok(()))
        .unwrap();
    assert_eq!(
        restored(
            &primary,
            Some(saved("note test: Text G", false)),
            Holds::Unknown,
            false
        ),
        (vec![("note test: Text G".to_string(), false)], false)
    );
    assert_eq!(
        primary.written("note test: Text G"),
        Written::PutBack(kate())
    );
    assert_eq!(primary.written("note test: dictation 9"), Written::Not);
    primary
        .write_with("note test: dictation 12", |_| Ok(()))
        .unwrap();
    assert_eq!(
        restored(&primary, None, Holds::Unknown, false),
        (vec![], true)
    );
    assert_eq!(primary.written("note test: dictation 12"), Written::Not);

    assert_eq!(
        restored(
            &primary,
            Some(saved("note test: Text F", false)),
            Holds::Dictation,
            false
        ),
        (vec![("note test: Text F".to_string(), false)], false)
    );
    assert_eq!(
        primary.written("note test: Text F"),
        Written::PutBack(kate())
    );
}

// A password goes back with its mark, or not at all: where that fails,
// PRIMARY is emptied rather than given the password without it.
#[test]
fn a_password_goes_back_with_its_mark_or_not_at_all() {
    let primary = PrimarySelection::default();
    primary
        .write_with("note test: dictation 10", |_| Ok(()))
        .unwrap();
    assert_eq!(
        restored(
            &primary,
            Some(saved("note test: hunter4", true)),
            Holds::Dictation,
            false
        ),
        (vec![("note test: hunter4".to_string(), true)], false)
    );
    primary
        .write_with("note test: dictation 11", |_| Ok(()))
        .unwrap();
    assert_eq!(
        restored(
            &primary,
            Some(saved("note test: hunter5", true)),
            Holds::Dictation,
            true
        ),
        (vec![("note test: hunter5".to_string(), true)], true)
    );
    assert_eq!(primary.written("note test: dictation 11"), Written::Not);
    assert_eq!(primary.written("note test: hunter5"), Written::Not);
}

// A password that can't go back with its mark empties PRIMARY only where
// it still holds the dictation when it comes to that: a selection made in
// the moment of the failed write stays, and so does what can't be told.
#[test]
fn emptying_after_a_password_that_could_not_go_back_takes_no_new_selection() {
    let primary = PrimarySelection::default();
    for (second, emptied) in [
        (Holds::Dictation, true),
        (Holds::Other, false),
        (Holds::Unknown, false),
    ] {
        primary
            .write_with("note test: dictation 13", |_| Ok(()))
            .unwrap();
        assert_eq!(
            restored_as(
                &primary,
                Some(saved("note test: hunter6", true)),
                &[Holds::Dictation, second],
                true
            ),
            (vec![("note test: hunter6".to_string(), true)], emptied),
            "PRIMARY holds {second:?} at the second look"
        );
        assert_eq!(primary.written("note test: hunter6"), Written::Not);
    }
}

// Where the session offers no primary selection to read, the put-back
// asks no other way (`wl-paste`) whether PRIMARY still holds the
// dictation: it can't be told, and it is put back as always.
#[test]
fn what_primary_holds_by_what_a_read_brought() {
    let dictation = hash_of("note test: dictation 14");
    let text = |text: &str, owner: Owner| PrimaryRead::Text {
        text: text.into(),
        owner,
    };
    for (case, read, holds) in [
        (
            "the dictation",
            text("note test: dictation 14", unknown()),
            Holds::Dictation,
        ),
        (
            "the dictation, DanyWhere's",
            text("note test: dictation 14", danywhere()),
            Holds::Dictation,
        ),
        (
            "its text in another program",
            text("note test: dictation 14", kate()),
            Holds::Other,
        ),
        ("another text", text("anders", unknown()), Holds::Other),
        ("empty", PrimaryRead::Empty, Holds::Other),
        ("a password", PrimaryRead::Secret, Holds::Other),
        ("not offered", PrimaryRead::NotOffered, Holds::Unknown),
        ("no answer", PrimaryRead::NoAnswer, Holds::Unknown),
        ("no display", PrimaryRead::NoDisplay, Holds::Unknown),
    ] {
        assert_eq!(holds_of(read, dictation), holds, "{case}");
    }
}

// A read that brings the dictation keeps what the own window said it has
// selected; another text forgets it, and so does the dictation's text
// where another program is known to hold it.
#[test]
fn only_a_text_of_the_persons_forgets_the_own_windows_selection() {
    let primary = PrimarySelection::default();
    primary
        .write_with("note test: dictation 15", |_| Ok(()))
        .unwrap();
    let own = OwnWindowSelection::default();
    own.note("note test: im Fenster");
    for owner in [unknown(), danywhere()] {
        primary.forget_own_window_after(&own, "note test: dictation 15", &owner);
        assert!(own.holds("note test: im Fenster"), "{owner:?}");
    }
    primary.forget_own_window_after(&own, "note test: dictation 15", &kate());
    assert!(!own.holds("note test: im Fenster"));
    own.note("note test: im Fenster");
    primary.forget_own_window_after(&own, "note test: anders", &unknown());
    assert!(!own.holds("note test: im Fenster"));
}

// The note decides the put-back: the dictation DanyWhere wrote is known as
// its own until the person's selection is back, and a selection that is no
// longer the dictation is never written over. Two values side by side keep
// their notes apart.
#[test]
fn the_own_dictation_is_known_and_a_changed_selection_is_not_written_over() {
    let primary = PrimarySelection::default();
    let beside = PrimarySelection::default();
    primary
        .write_with("note test: dictation 16", |_| Ok(()))
        .unwrap();
    assert_eq!(
        primary.written("note test: dictation 16"),
        Written::Dictation
    );
    assert_eq!(beside.written("note test: dictation 16"), Written::Not);
    beside
        .write_with("note test: dictation 18", |_| Ok(()))
        .unwrap();
    assert_eq!(primary.written("note test: dictation 18"), Written::Not);
    assert_eq!(
        restored(
            &primary,
            Some(saved("note test: Text H", false)),
            Holds::Dictation,
            false
        ),
        (vec![("note test: Text H".to_string(), false)], false)
    );
    assert_eq!(
        primary.written("note test: Text H"),
        Written::PutBack(kate())
    );
    assert_eq!(primary.written("note test: dictation 16"), Written::Not);
    assert_eq!(beside.written("note test: Text H"), Written::Not);
    assert_eq!(
        beside.written("note test: dictation 18"),
        Written::Dictation
    );

    primary
        .write_with("note test: dictation 17", |_| Ok(()))
        .unwrap();
    assert_eq!(
        restored(
            &primary,
            Some(saved("note test: Text I", false)),
            Holds::Other,
            false
        ),
        (vec![], false)
    );
    assert_eq!(primary.written("note test: dictation 17"), Written::Not);
    assert_eq!(primary.written("note test: Text I"), Written::Not);
    assert_eq!(
        beside.written("note test: dictation 18"),
        Written::Dictation
    );
}
