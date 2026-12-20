//! What the exit's rule makes of the pieces (`workflow::Pieces`): text
//! along or not, the text and the context disabled, removed or kept.

use crate::context_collection::tests::{piece, FakeFile, AT};
use crate::context_collection::{
    listing, Added, AfterUse, ContextCollection, MarkedDisabled, Outcome, Role, AFTER_USE,
};
use crate::workflow::After;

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

fn one(text: &str, role: Role, disabled: bool) -> (String, Role, bool) {
    (text.to_string(), role, disabled)
}

/// A collection with a context piece and a text piece.
fn both() -> (FakeFile, ContextCollection, String) {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    let context = add(&collection, "the thread", Role::Context, AT);
    add(&collection, "the mail", Role::Text, AT + 1);
    (file, collection, context)
}

#[test]
fn the_rule_s_reading_of_what_becomes_of_the_text() {
    assert_eq!(AfterUse::of(&After::Disabled), AFTER_USE);
    let removed = AfterUse::of(&After::Removed);
    assert!(removed.changes && !removed.stays_disabled);
    let kept_new = AfterUse::of(&After::Kept);
    assert!(!kept_new.changes);
    // One this build doesn't know is the factory's.
    assert_eq!(
        AfterUse::of(&After::Unknown("later".to_string())),
        AFTER_USE
    );
    // An instruction alone takes disabled text by every rule.
    for after in [After::Disabled, After::Removed, After::Kept] {
        assert!(AfterUse::of(&after).instruction_takes_disabled(true, false, false));
    }
}

#[test]
fn without_text_along_a_dictation_takes_and_reserves_no_text_new_or_disabled() {
    let (_, collection, _) = both();
    // The text disabled by an earlier dictation.
    let first = collection.take_at_end(false);
    collection
        .dictation_over(&first.text, Outcome::Inserted)
        .unwrap();
    let taken = collection.take_at_end_by(true, false);
    assert!(taken.text.is_empty());
    assert!(taken.disabled.is_empty(), "no disabled text either");
    assert_eq!(taken.text_left.pieces, 0, "nothing new left behind");
    assert_eq!(taken.context.len(), 1);
    assert_eq!(taken.context_ids.len(), 1);

    let (_, collection, _) = both();
    let taken = collection.take_at_end_by(true, false);
    assert!(taken.text.is_empty());
    assert_eq!(taken.text_left.pieces, 1);
    assert_eq!(taken.text_left.chars, "the mail".chars().count());
    // Nothing reserved: the next dictation takes it.
    assert_eq!(collection.take_at_end(false).text.pieces().len(), 1);
}

#[test]
fn the_text_rule_disables_removes_or_keeps_the_text_after_a_result() {
    for (after, left) in [
        (After::Disabled, vec![one("the mail", Role::Text, true)]),
        (After::Removed, vec![]),
        (After::Kept, vec![one("the mail", Role::Text, false)]),
    ] {
        for outcome in [Outcome::Inserted, Outcome::Copied, Outcome::Kept] {
            let (file, collection, _) = both();
            let taken = collection.take_at_end(false);
            collection
                .dictation_over_after(&taken.text, outcome, &after)
                .unwrap();
            let mut expected = vec![one("the thread", Role::Context, false)];
            expected.extend(left.clone());
            assert_eq!(kept(&collection), expected, "{after:?} {outcome:?}");
            assert_eq!(kept(&file.load().0), expected, "{after:?} {outcome:?}");
            // Reserved no longer: kept new, the next dictation takes it.
            let next = collection.take_at_end(false).text.pieces().len();
            assert_eq!(next, usize::from(after == After::Kept), "{after:?}");
        }
        // Without a result it stays new, whatever the rule.
        for outcome in [
            Outcome::Cancelled,
            Outcome::Failed,
            Outcome::PostProcessingWithoutResult,
        ] {
            let (_, collection, _) = both();
            let taken = collection.take_at_end(false);
            collection
                .dictation_over_after(&taken.text, outcome, &after)
                .unwrap();
            assert_eq!(
                kept(&collection),
                [
                    one("the thread", Role::Context, false),
                    one("the mail", Role::Text, false)
                ],
                "{after:?} {outcome:?}"
            );
        }
    }
}

#[test]
fn kept_text_goes_once_new_text_was_collected_meanwhile_as_by_every_rule() {
    // New text collected since the pieces were taken starts a new
    // collection, whatever the rule: the text used goes, for `Kept` as
    // for `Disabled` and `Removed`.
    for after in [After::Disabled, After::Removed, After::Kept] {
        let (_, collection, _) = both();
        let taken = collection.take_at_end(false);
        add(&collection, "the reply", Role::Text, AT + 5);
        collection
            .dictation_over_after(&taken.text, Outcome::Inserted, &after)
            .unwrap();
        assert_eq!(
            kept(&collection),
            [
                one("the thread", Role::Context, false),
                one("the reply", Role::Text, false),
            ],
            "{after:?}"
        );
    }
}

#[test]
fn kept_text_stays_new_without_new_text_collected_meanwhile() {
    let (_, collection, _) = both();
    let taken = collection.take_at_end(false);
    // Context collected meanwhile is no new text.
    add(&collection, "the note", Role::Context, AT + 5);
    collection
        .dictation_over_after(&taken.text, Outcome::Inserted, &After::Kept)
        .unwrap();
    assert_eq!(
        kept(&collection),
        [
            one("the thread", Role::Context, false),
            one("the mail", Role::Text, false),
            one("the note", Role::Context, false),
        ]
    );
}

#[test]
fn the_context_rule_disables_removes_or_keeps_the_context_that_went_along() {
    for (after, left) in [
        (
            After::Disabled,
            vec![one("the thread", Role::Context, true)],
        ),
        (After::Removed, vec![]),
        (After::Kept, vec![one("the thread", Role::Context, false)]),
    ] {
        let (file, collection, context) = both();
        let other = add(&collection, "the minutes", Role::Context, AT + 2);
        collection
            .context_over(std::slice::from_ref(&context), &after)
            .unwrap();
        let mut expected = left.clone();
        expected.push(one("the mail", Role::Text, false));
        expected.push(one("the minutes", Role::Context, false));
        assert_eq!(kept(&collection), expected, "{after:?}");
        assert_eq!(kept(&file.load().0), expected, "{after:?}");
        // The other context piece didn't go along: it stays as it is.
        assert!(collection
            .pieces()
            .iter()
            .any(|piece| piece.id == other && !piece.disabled));
    }
}

#[test]
fn a_disabled_context_piece_goes_along_with_no_dictation_until_it_is_enabled_or_moved() {
    let (file, collection, context) = both();
    collection
        .context_over(std::slice::from_ref(&context), &After::Disabled)
        .unwrap();
    assert!(collection.context_pieces().is_empty());
    let taken = collection.take_at_end(true);
    assert!(taken.context.is_empty());
    assert!(taken.context_ids.is_empty());
    assert_eq!(taken.tally.pieces, 0);
    assert_eq!(collection.tallies().context.pieces, 0);
    assert_eq!(collection.free_tallies().context.pieces, 0);
    collection
        .dictation_over(&taken.text, Outcome::Failed)
        .unwrap();
    // Counted among the pieces it holds, and listed as disabled.
    assert_eq!(collection.count_of(Role::Context), 1);
    let listed = listing::listing(Some(&collection));
    assert!(listed.context.iter().all(|piece| piece.disabled));
    // A restart keeps it so.
    let (again, _) = file.load();
    assert!(again.context_pieces().is_empty());
    // The page switches it on again.
    assert!(collection.enable(&context).unwrap().is_some());
    assert_eq!(collection.context_pieces().len(), 1);
    assert_eq!(collection.tallies().context.pieces, 1);
    // Moved, it comes new too.
    collection
        .context_over(std::slice::from_ref(&context), &After::Disabled)
        .unwrap();
    collection.move_to(&context, Role::Text).unwrap();
    collection.move_to(&context, Role::Context).unwrap();
    assert_eq!(collection.context_pieces().len(), 1);
}

#[test]
fn new_text_collected_leaves_a_disabled_context_piece_alone() {
    let (_, collection, context) = both();
    collection
        .context_over(std::slice::from_ref(&context), &After::Disabled)
        .unwrap();
    add(&collection, "another mail", Role::Text, AT + 9);
    assert!(kept(&collection).contains(&one("the thread", Role::Context, true)));
}

#[test]
fn the_context_rule_leaves_a_piece_moved_to_the_text_meanwhile_alone() {
    let (_, collection, context) = both();
    collection.move_to(&context, Role::Text).unwrap();
    for after in [After::Disabled, After::Removed] {
        assert!(matches!(
            collection
                .context_over(std::slice::from_ref(&context), &after)
                .unwrap(),
            MarkedDisabled::Nothing { .. }
        ));
    }
    assert!(kept(&collection).contains(&one("the thread", Role::Text, false)));
}

#[test]
fn text_that_goes_in_later_follows_the_rule_kept_with_its_entry() {
    for (after, left) in [
        (After::Disabled, vec![one("the mail", Role::Text, true)]),
        (After::Removed, vec![]),
        (After::Kept, vec![one("the mail", Role::Text, false)]),
    ] {
        let file = FakeFile::default();
        let (collection, _) = file.load();
        let id = add(&collection, "the mail", Role::Text, AT);
        collection
            .disable_after_use_by(std::slice::from_ref(&id), &after)
            .unwrap();
        assert_eq!(kept(&collection), left, "{after:?}");
    }
}
