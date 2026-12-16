//! Disabled text (user, 2026-12-16): it stays, marked, and only a
//! spoken instruction alone takes it again.

use crate::context_collection::tests::{piece, FakeFile, AT};
use crate::context_collection::{
    listing, Added, AfterUse, ContextCollection, MarkedDisabled, Outcome, Role, TextPieces,
    AFTER_USE,
};

fn add(collection: &ContextCollection, text: &str, role: Role, at: i64) -> String {
    match collection
        .add_as(piece(text, "Mail", "Inbox"), role, at)
        .expect("added")
    {
        Added::Piece { piece, .. } => piece.id,
        Added::Blank { .. } => panic!("not added"),
    }
}

/// Each piece's text, role and mark, in order.
fn kept(collection: &ContextCollection) -> Vec<(String, Role, bool)> {
    collection
        .pieces()
        .into_iter()
        .map(|piece| (piece.text, piece.role, piece.disabled))
        .collect()
}

fn texts(pieces: &TextPieces) -> Vec<String> {
    pieces
        .pieces()
        .iter()
        .map(|piece| piece.text.clone())
        .collect()
}

/// A collection with a mail in the text, which a dictation took and put in
/// as `outcome`.
fn after(outcome: Outcome) -> (FakeFile, ContextCollection) {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    add(&collection, "context", Role::Context, AT);
    add(&collection, "the mail", Role::Text, AT + 1);
    let taken = collection.take_at_end(true);
    assert_eq!(texts(&taken.text), ["the mail"]);
    collection.dictation_over(&taken.text, outcome).unwrap();
    (file, collection)
}

#[test]
fn a_result_that_went_in_leaves_its_text_pieces_there_disabled() {
    for outcome in [Outcome::Inserted, Outcome::Copied, Outcome::Kept] {
        let (file, collection) = after(outcome);
        assert_eq!(
            kept(&collection),
            [
                ("context".to_string(), Role::Context, false),
                ("the mail".to_string(), Role::Text, true),
            ],
            "{outcome:?}"
        );
        // On the disk, and after a restart.
        assert_eq!(
            kept(&file.load().0),
            kept(&collection),
            "{outcome:?}: read again"
        );
    }
}

#[test]
fn after_a_cancel_or_a_failure_they_stay_new() {
    for outcome in [
        Outcome::Cancelled,
        Outcome::Failed,
        Outcome::PostProcessingWithoutResult,
    ] {
        let (_, collection) = after(outcome);
        assert_eq!(
            kept(&collection)[1],
            ("the mail".to_string(), Role::Text, false),
            "{outcome:?}"
        );
        assert_eq!(
            texts(&collection.take_at_end(false).text),
            ["the mail"],
            "{outcome:?}"
        );
    }
}

#[test]
fn a_dictation_takes_no_disabled_text_but_hands_it_on_for_an_instruction_alone() {
    let (_, collection) = after(Outcome::Inserted);
    for _ in 0..3 {
        let taken = collection.take_at_end(false);
        assert!(taken.text.is_empty());
        assert_eq!(texts(&taken.disabled), ["the mail"]);
        // Not reserved: it stays disabled, however often it is worked on.
        collection
            .dictation_over(&taken.text, Outcome::Inserted)
            .unwrap();
    }
    assert_eq!(
        kept(&collection)[1],
        ("the mail".to_string(), Role::Text, true)
    );
}

#[test]
fn the_numbers_count_only_what_goes_along_with_the_next_dictation() {
    let (_, collection) = after(Outcome::Inserted);
    let tallies = collection.tallies();
    assert_eq!(tallies.text.pieces, 0);
    assert_eq!(tallies.context.pieces, 1);
    assert_eq!(collection.free_tallies().text.pieces, 0);
    // The page lists it, marked.
    let shown = listing::listing(Some(&collection));
    assert_eq!(shown.text.len(), 1);
    assert!(shown.text[0].disabled);
    assert!(!shown.context[0].disabled);
    assert_eq!(shown.tallies.text.pieces, 0);
}

#[test]
fn new_text_removes_the_disabled_text_and_starts_a_new_collection() {
    let (file, collection) = after(Outcome::Inserted);
    add(&collection, "a new paragraph", Role::Text, AT + 5);
    assert_eq!(
        kept(&collection),
        [
            ("context".to_string(), Role::Context, false),
            ("a new paragraph".to_string(), Role::Text, false),
        ]
    );
    assert_eq!(kept(&file.load().0), kept(&collection));
    // Context collected beside it changes nothing.
    let (_, collection) = after(Outcome::Inserted);
    add(&collection, "more context", Role::Context, AT + 5);
    assert_eq!(
        kept(&collection)[1],
        ("the mail".to_string(), Role::Text, true)
    );
}

/// New text collected while a dictation that took disabled text runs (an
/// instruction alone): the disabled text goes from the collection, the
/// dictation keeps the copy it took.
#[test]
fn a_dictation_under_way_keeps_the_disabled_text_it_took_when_new_text_comes() {
    let (_, collection) = after(Outcome::Inserted);
    let taken = collection.take_at_end(false);
    add(&collection, "new", Role::Text, AT + 5);
    assert_eq!(texts(&taken.disabled), ["the mail"]);
    collection
        .dictation_over(&taken.text, Outcome::Inserted)
        .unwrap();
    assert_eq!(
        kept(&collection)[1..],
        [("new".to_string(), Role::Text, false)]
    );
}

/// A dictation that took text while new text came: the new text starts a
/// new collection, so what the dictation took goes once its result is in,
/// instead of staying disabled beside it, where an instruction alone would
/// later work on both.
#[test]
fn text_collected_during_a_recording_replaces_what_the_dictation_took() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    add(&collection, "first", Role::Text, AT);
    let taken = collection.take_at_end(false);
    add(&collection, "second", Role::Text, AT + 5);
    match collection
        .dictation_over(&taken.text, Outcome::Inserted)
        .unwrap()
    {
        MarkedDisabled::Pieces { marked, left } => {
            assert_eq!(marked.len(), 1);
            assert_eq!(left.text.pieces, 1);
        }
        MarkedDisabled::Nothing { .. } => panic!("nothing changed"),
    }
    assert_eq!(
        kept(&collection),
        [("second".to_string(), Role::Text, false)]
    );
    assert_eq!(kept(&file.load().0), kept(&collection));
    assert_eq!(
        texts(&collection.take_at_end(false).disabled),
        [] as [String; 0]
    );
    // Without new text meanwhile it stays, disabled.
    let (_, collection) = after(Outcome::Inserted);
    assert_eq!(
        kept(&collection)[1],
        ("the mail".to_string(), Role::Text, true)
    );
}

#[test]
fn removing_clearing_and_moving_treat_disabled_text_as_any_piece() {
    // The newest piece, by itself.
    let (_, collection) = after(Outcome::Inserted);
    collection.remove_newest().unwrap();
    assert_eq!(kept(&collection).len(), 1);
    // Clear Text.
    let (_, collection) = after(Outcome::Inserted);
    collection.remove_role(Role::Text).unwrap();
    assert_eq!(
        kept(&collection),
        [("context".to_string(), Role::Context, false)]
    );
    // One by its id.
    let (_, collection) = after(Outcome::Inserted);
    let id = collection.pieces()[1].id.clone();
    collection.remove(&id).unwrap();
    assert_eq!(kept(&collection).len(), 1);
    // Remove All.
    let (_, collection) = after(Outcome::Inserted);
    collection.clear().unwrap();
    assert!(kept(&collection).is_empty());
    // To the context and back: new again.
    let (_, collection) = after(Outcome::Inserted);
    let id = collection.pieces()[1].id.clone();
    collection.move_to(&id, Role::Context).unwrap();
    assert_eq!(
        kept(&collection)[1],
        ("the mail".to_string(), Role::Context, false)
    );
    collection.place(&id, Role::Text, 0).unwrap();
    assert_eq!(
        kept(&collection)[1],
        ("the mail".to_string(), Role::Text, false)
    );
    // Up and down within the text: still disabled.
    let (_, collection) = after(Outcome::Inserted);
    let id = collection.pieces()[1].id.clone();
    collection.place(&id, Role::Text, 0).unwrap();
    assert_eq!(
        kept(&collection)[1],
        ("the mail".to_string(), Role::Text, true)
    );
}

#[test]
fn putting_an_entry_in_again_disables_its_pieces_and_keeps_them() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    let id = add(&collection, "the mail", Role::Text, AT);
    match collection
        .disable_after_use(std::slice::from_ref(&id))
        .unwrap()
    {
        MarkedDisabled::Pieces { marked, left } => {
            assert_eq!(marked.len(), 1);
            assert_eq!(left.text.pieces, 0);
        }
        MarkedDisabled::Nothing { .. } => panic!("nothing marked"),
    }
    assert_eq!(
        kept(&collection),
        [("the mail".to_string(), Role::Text, true)]
    );
    // Once more: nothing changes, nothing is written.
    let writes = file.state().writes;
    assert!(matches!(
        collection.disable_after_use(&[id]).unwrap(),
        MarkedDisabled::Nothing { .. }
    ));
    assert_eq!(file.state().writes, writes);
}

#[test]
fn the_file_says_disabled_only_where_it_is_so_and_a_file_without_it_reads_new() {
    let (file, _) = after(Outcome::Inserted);
    let written: serde_json::Value = serde_json::from_slice(&file.bytes().unwrap()).unwrap();
    let pieces = written["pieces"].as_array().unwrap();
    assert_eq!(
        pieces[0].get("disabled"),
        None,
        "the context piece: no field"
    );
    assert_eq!(pieces[1]["disabled"], true);
    // A file of the build before, without the mark: new text.
    let before = br#"{"version":1,"pieces":[{"id":"00000000000000a1","text":"the mail","taken_at_ms":1797000000001,"role":"text"}]}"#;
    let (collection, _) = FakeFile::holding(before).load();
    assert_eq!(
        kept(&collection),
        [("the mail".to_string(), Role::Text, false)]
    );
}

// ---- the rule, in one place (`AFTER_USE`) --------------------------------

/// The first decision: text a result went in with stays, disabled, or
/// goes. Today it stays; the other answer removes it, and nothing else
/// changes.
#[test]
fn the_rule_text_a_result_went_in_with_stays_disabled() {
    // Today's answer.
    assert_eq!(
        (
            AFTER_USE.stays_disabled,
            AFTER_USE.instruction_alone_takes_it
        ),
        (true, true)
    );
    let (_, collection) = after(Outcome::Inserted);
    assert_eq!(
        kept(&collection)[1],
        ("the mail".to_string(), Role::Text, true)
    );
    // The other answer.
    let file = FakeFile::default();
    let (collection, _) = file.load();
    add(&collection, "context", Role::Context, AT);
    add(&collection, "the mail", Role::Text, AT + 1);
    let taken = collection.take_at_end(true);
    let removing = AfterUse {
        stays_disabled: false,
        ..AFTER_USE
    };
    collection
        .dictation_over_by(&taken.text, Outcome::Inserted, removing)
        .unwrap();
    assert_eq!(
        kept(&collection),
        [("context".to_string(), Role::Context, false)]
    );
    assert_eq!(kept(&file.load().0), kept(&collection));
}

/// The second decision: a spoken instruction alone, with nothing said
/// before its key and no new text, takes the disabled text again. Today it
/// does; the other answer leaves it alone, and the instruction asks the
/// model without it.
#[test]
fn the_rule_an_instruction_alone_takes_disabled_text_again() {
    // (instruction heard, something said before the key, new text there)
    // → takes it.
    for (heard, said_before, new_text, takes) in [
        (true, false, false, true),
        (true, true, false, false),
        (true, false, true, false),
        (false, false, false, false),
    ] {
        assert_eq!(
            AFTER_USE.instruction_takes_disabled(heard, said_before, new_text),
            takes,
            "{heard} {said_before} {new_text}"
        );
    }
    let leaving = AfterUse {
        instruction_alone_takes_it: false,
        ..AFTER_USE
    };
    assert!(!leaving.instruction_takes_disabled(true, false, false));
}

// ---- switching it back on -------------------------------------------------

/// On the page Pieces a disabled text can be switched on again: it goes
/// along with the next dictation as new text, on the disk too.
#[test]
fn disabled_text_switched_on_again_goes_with_the_next_dictation() {
    let (file, collection) = after(Outcome::Inserted);
    let id = collection.pieces()[1].id.clone();
    let left = collection.enable(&id).unwrap().expect("switched on");
    assert_eq!(left.text.pieces, 1);
    assert_eq!(
        kept(&collection)[1],
        ("the mail".to_string(), Role::Text, false)
    );
    assert_eq!(kept(&file.load().0), kept(&collection));
    assert_eq!(texts(&collection.take_at_end(false).text), ["the mail"]);
    // A piece that is on already, a context piece or an id that isn't
    // there change nothing and write nothing.
    let writes = file.state().writes;
    let context = collection.pieces()[0].id.clone();
    for id in [id.as_str(), context.as_str(), "0000000000000000"] {
        assert_eq!(collection.enable(id).unwrap(), None, "{id}");
    }
    assert_eq!(file.state().writes, writes);
}

/// Switched on, it lets the overlay, the menu bar and the page count it
/// again, and the window hears of it.
#[test]
fn switching_on_tells_the_window_the_new_numbers() {
    let (_, collection) = after(Outcome::Inserted);
    let id = collection.pieces()[1].id.clone();
    let events = crate::events::testing::RecordingSink::default();
    let shown = listing::enable_piece(&collection, &id, &events).unwrap();
    assert!(!shown.text[0].disabled);
    assert_eq!(shown.tallies.text.pieces, 1);
    assert_eq!(events.take().len(), 1);
}

/// A piece collected before and switched on again while a dictation runs
/// is no new text: what the dictation took stays, disabled, beside it.
#[test]
fn a_piece_switched_on_during_a_dictation_is_no_new_text() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    let older = add(&collection, "older", Role::Text, AT);
    let used = add(&collection, "used", Role::Text, AT + 5);
    let first = collection.take_at_end(false);
    collection
        .dictation_over(&first.text, Outcome::Inserted)
        .unwrap();
    collection.enable(&used).unwrap().expect("switched on");
    let taken = collection.take_at_end(false);
    assert_eq!(texts(&taken.text), ["used"]);
    collection.enable(&older).unwrap().expect("switched on");
    collection
        .dictation_over(&taken.text, Outcome::Inserted)
        .unwrap();
    assert_eq!(
        kept(&collection),
        [
            ("older".to_string(), Role::Text, false),
            ("used".to_string(), Role::Text, true)
        ]
    );
}
