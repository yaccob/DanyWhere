use super::*;

use crate::context_collection::tests::{assert_no_marker, piece, FakeFile, AT, MARKERS};
use crate::context_collection::{Opened, Outcome, Removed};
use crate::events::testing::RecordingSink;

/// The event for a collection with context pieces only.
fn changed(pieces: u32, chars: u32) -> CoreEvent {
    changed_both((0, 0), (pieces, chars))
}

/// The event for `text` and `context` pieces with their characters.
fn changed_both(text: (u32, u32), context: (u32, u32)) -> CoreEvent {
    CoreEvent::CollectedContextChanged(CollectionTallies {
        text: ContextTally {
            pieces: text.0,
            chars: text.1,
        },
        context: ContextTally {
            pieces: context.0,
            chars: context.1,
        },
    })
}

/// Three pieces, a second apart: Mail, Chat, and one without application
/// or title.
fn three(collection: &ContextCollection) -> Vec<String> {
    let mut ids = Vec::new();
    for (index, new) in [
        piece(
            "The quokkamarker report is due.",
            "Mail",
            "Re: pangolinmarker",
        ),
        piece("Lunch at the axolotlmarker café?", "Chat", "Liesel Varga"),
        NewPiece {
            text: "Bare quokkamarker".to_string(),
            ..NewPiece::default()
        },
    ]
    .into_iter()
    .enumerate()
    {
        match collection.add(new, AT + index as i64 * 1000).unwrap() {
            Added::Piece { piece, .. } => ids.push(piece.id),
            Added::Blank { .. } => panic!("not added"),
        }
    }
    ids
}

/// Fails when an event's Debug output holds a text or a title.
fn assert_quiet(events: &[CoreEvent]) {
    for event in events {
        assert_no_marker("an event", &format!("{event:?}"));
    }
}

#[test]
fn the_list_has_each_collection_in_its_order_with_every_field_and_the_tallies() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    let ids = three(&collection);
    let shown = listing(Some(&collection));
    assert_eq!(
        shown,
        CollectedContext {
            text: Vec::new(),
            context: vec![
                ListedPiece {
                    id: ids[0].clone(),
                    text: "The quokkamarker report is due.".to_string(),
                    app_name: Some("Mail".to_string()),
                    window_title: Some("Re: pangolinmarker".to_string()),
                    taken_at_ms: AT,
                    role: Role::Context,
                    chars: 31,
                    disabled: false,
                },
                ListedPiece {
                    id: ids[1].clone(),
                    text: "Lunch at the axolotlmarker café?".to_string(),
                    app_name: Some("Chat".to_string()),
                    window_title: Some("Liesel Varga".to_string()),
                    taken_at_ms: AT + 1000,
                    role: Role::Context,
                    chars: 32,
                    disabled: false,
                },
                ListedPiece {
                    id: ids[2].clone(),
                    text: "Bare quokkamarker".to_string(),
                    app_name: None,
                    window_title: None,
                    taken_at_ms: AT + 2000,
                    role: Role::Context,
                    chars: 17,
                    disabled: false,
                },
            ],
            tallies: CollectionTallies {
                text: ContextTally::default(),
                context: ContextTally {
                    pieces: 3,
                    chars: 80
                },
            },
            unreadable: None,
        }
    );
    // As the window reads it.
    let json = serde_json::to_value(&shown).unwrap();
    assert_eq!(json["context"][2]["app_name"], serde_json::Value::Null);
    assert_eq!(json["context"][1]["taken_at_ms"], AT + 1000);
    assert_eq!(json["context"][1]["role"], "context");
    assert_eq!(
        json["tallies"],
        serde_json::json!({
            "text": { "pieces": 0, "chars": 0 },
            "context": { "pieces": 3, "chars": 80 }
        })
    );
    assert_eq!(json["unreadable"], serde_json::Value::Null);
    // The Debug output holds neither a text nor a title.
    assert_no_marker("the listing's Debug output", &format!("{shown:?}"));
}

#[test]
fn an_empty_collection_lists_nothing_and_none_is_one_that_cant_be_opened() {
    let (collection, _) = FakeFile::default().load();
    assert_eq!(listing(Some(&collection)), CollectedContext::default());
    assert_eq!(
        listing(None),
        CollectedContext {
            unreadable: Some(Unreadable::Blocked),
            ..CollectedContext::default()
        }
    );
}

#[test]
fn the_list_says_why_the_file_couldnt_be_used() {
    let (collection, opened) = FakeFile::holding(b"quokkamarker").load();
    assert!(matches!(opened, Opened::SetAside { .. }));
    assert_eq!(
        listing(Some(&collection)).unreadable,
        Some(Unreadable::SetAside)
    );
    let file = FakeFile::holding(b"{}");
    file.state().read_fails = Some("permission denied".to_string());
    let (collection, _) = file.load();
    assert_eq!(
        listing(Some(&collection)).unreadable,
        Some(Unreadable::Blocked)
    );
    let json = serde_json::to_value(listing(Some(&collection))).unwrap();
    assert_eq!(json["unreadable"], "blocked");
}

#[test]
fn removing_a_piece_that_is_there_tells_the_window_once() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    let ids = three(&collection);
    let events = RecordingSink::default();
    let shown = remove_piece(&collection, &ids[1], &events).unwrap();
    assert_eq!(events.take(), vec![changed(2, 48)]);
    assert_eq!(
        shown
            .context
            .iter()
            .map(|p| p.id.clone())
            .collect::<Vec<_>>(),
        vec![ids[0].clone(), ids[2].clone()]
    );
    assert_eq!(
        shown.tallies.context,
        ContextTally {
            pieces: 2,
            chars: 48
        }
    );
    assert_eq!(shown, listing(Some(&collection)));
}

#[test]
fn removing_a_piece_that_is_gone_tells_nothing_and_lists_what_is_there() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    let ids = three(&collection);
    let events = RecordingSink::default();
    remove_piece(&collection, &ids[0], &events).unwrap();
    events.take();
    let writes = file.state().writes;
    let shown = remove_piece(&collection, &ids[0], &events).unwrap();
    assert_eq!(events.take(), Vec::new());
    assert_eq!(
        shown.tallies.context,
        ContextTally {
            pieces: 2,
            chars: 49
        }
    );
    assert_eq!(shown, listing(Some(&collection)));
    let shown = remove_piece(&collection, "no-such-id", &events).unwrap();
    assert_eq!(events.take(), Vec::new());
    assert_eq!(shown.context.len(), 2);
    assert_eq!(file.state().writes, writes, "nothing written");
}

#[test]
fn removing_the_last_piece_tells_zero() {
    let (collection, _) = FakeFile::default().load();
    let ids = three(&collection);
    let events = RecordingSink::default();
    for id in &ids {
        remove_piece(&collection, id, &events).unwrap();
    }
    assert_eq!(
        events.take(),
        vec![changed(2, 49), changed(1, 17), changed(0, 0)]
    );
}

#[test]
fn removing_all_tells_the_window_once_and_again_nothing() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    three(&collection);
    let events = RecordingSink::default();
    let shown = remove_all(&collection, &events).unwrap();
    assert_eq!(shown, CollectedContext::default());
    assert_eq!(events.take(), vec![changed(0, 0)]);
    assert_eq!(file.bytes(), None);
    let shown = remove_all(&collection, &events).unwrap();
    assert_eq!(shown, CollectedContext::default());
    assert_eq!(events.take(), Vec::new());
}

#[test]
fn removing_all_after_a_file_was_set_aside_removes_it_and_tells_the_window() {
    let file = FakeFile::holding(b"quokkamarker, not JSON");
    let (collection, _) = file.load();
    let events = RecordingSink::default();
    let shown = remove_all(&collection, &events).unwrap();
    assert_eq!(shown, CollectedContext::default());
    assert_eq!(events.take(), vec![changed(0, 0)]);
    assert!(file.state().set_aside.is_empty());
}

#[test]
fn removing_all_from_a_file_that_couldnt_be_opened_removes_it() {
    let file = FakeFile::holding(b"quokkamarker");
    file.state().read_fails = Some("permission denied".to_string());
    let (collection, _) = file.load();
    let events = RecordingSink::default();
    let shown = remove_all(&collection, &events).unwrap();
    assert_eq!(shown.unreadable, None);
    assert_eq!(events.take(), vec![changed(0, 0)]);
    assert_eq!(file.bytes(), None);
}

#[test]
fn adding_tells_the_window_and_a_blank_text_tells_nothing() {
    let (collection, _) = FakeFile::default().load();
    let events = RecordingSink::default();
    add(
        &collection,
        piece("A quokkamarker note", "Notes", "pangolinmarker"),
        AT,
        &events,
    )
    .unwrap();
    assert_eq!(events.take(), vec![changed(1, 19)]);
    let blank = add(
        &collection,
        NewPiece {
            text: " \n\t".to_string(),
            ..NewPiece::default()
        },
        AT,
        &events,
    )
    .unwrap();
    assert!(matches!(blank, Added::Blank { .. }));
    assert_eq!(events.take(), Vec::new());
}

#[test]
fn a_change_that_fails_tells_nothing_and_its_error_holds_no_text() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    let ids = three(&collection);
    file.state().write_fails = true;
    let events = RecordingSink::default();
    let errors = [
        add(
            &collection,
            piece("axolotlmarker", "Mail", "pangolinmarker"),
            AT,
            &events,
        )
        .unwrap_err(),
        remove_piece(&collection, &ids[0], &events).unwrap_err(),
        remove_all(&collection, &events).unwrap_err(),
    ];
    assert_eq!(events.take(), Vec::new());
    for error in errors {
        assert_no_marker("the error", &error.to_string());
        assert_no_marker("the error", &format!("{error:?}"));
    }
    assert_eq!(listing(Some(&collection)).context.len(), 3);
}

#[test]
fn no_event_holds_a_text_or_a_title() {
    let (collection, _) = FakeFile::default().load();
    let events = RecordingSink::default();
    let mut sent = Vec::new();
    for marker in MARKERS {
        add(&collection, piece(marker, marker, marker), AT, &events).unwrap();
        sent.extend(events.take());
    }
    let first = collection.pieces()[0].id.clone();
    remove_piece(&collection, &first, &events).unwrap();
    remove_all(&collection, &events).unwrap();
    sent.extend(events.take());
    assert_eq!(sent.len(), 5);
    assert_quiet(&sent);
    // The removal's own outcome names no text either.
    assert!(matches!(
        collection.remove_all(),
        Ok(Removed::Nothing { .. })
    ));
}

#[test]
fn a_file_an_earlier_run_set_aside_is_listed_and_removing_all_removes_it() {
    let file = FakeFile::default();
    file.state().set_aside.push(b"quokkamarker".to_vec());
    let (collection, _) = file.load();
    let shown = listing(Some(&collection));
    assert!(shown.context.is_empty());
    assert_eq!(shown.unreadable, Some(Unreadable::SetAside));

    let events = RecordingSink::default();
    let shown = remove_all(&collection, &events).unwrap();
    assert_eq!(shown.unreadable, None);
    assert!(file.state().set_aside.is_empty());
    assert_eq!(events.take(), vec![changed(0, 0)]);
}

#[test]
fn the_page_lists_both_collections_and_every_change_tells_both_numbers() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    let sink = RecordingSink::default();
    let context = match add(&collection, piece("ctx", "Mail", "Inbox"), AT, &sink).unwrap() {
        Added::Piece { piece, .. } => piece.id,
        Added::Blank { .. } => panic!("not added"),
    };
    let text = match add_as(
        &collection,
        piece("a text piece", "Mail", "Inbox"),
        Role::Text,
        AT + 1,
        &sink,
    )
    .unwrap()
    {
        Added::Piece { piece, .. } => piece.id,
        Added::Blank { .. } => panic!("not added"),
    };
    assert_eq!(
        sink.take(),
        vec![changed(1, 3), changed_both((1, 12), (1, 3))]
    );
    let shown = listing(Some(&collection));
    let ids = |list: &[ListedPiece]| list.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&shown.text), std::slice::from_ref(&text));
    assert_eq!(ids(&shown.context), std::slice::from_ref(&context));
    assert_eq!(shown.text[0].role, Role::Text);
    assert_eq!(
        shown.tallies,
        CollectionTallies {
            text: ContextTally {
                pieces: 1,
                chars: 12
            },
            context: ContextTally {
                pieces: 1,
                chars: 3
            },
        }
    );

    // Each change through here tells both numbers once.
    let moved = place_piece(&collection, &text, Role::Context, 0, &sink).unwrap();
    assert_eq!(ids(&moved.context), [text.clone(), context.clone()]);
    assert!(moved.text.is_empty());
    assert_eq!(sink.take(), vec![changed(2, 15)]);
    move_down(&collection, &text, &sink).unwrap();
    assert_eq!(sink.take(), vec![changed(2, 15)]);
    move_up(&collection, &text, &sink).unwrap();
    assert_eq!(sink.take(), vec![changed(2, 15)]);
    move_to(&collection, &text, Role::Text, &sink).unwrap();
    assert_eq!(sink.take(), vec![changed_both((1, 12), (1, 3))]);
    remove_role(&collection, Role::Context, &sink).unwrap();
    assert_eq!(sink.take(), vec![changed_both((1, 12), (0, 0))]);
    assert_eq!(
        ids(&listing(Some(&collection)).text),
        std::slice::from_ref(&text)
    );
    // The newest of both goes, a text piece too.
    remove_newest(&collection, &sink).unwrap();
    assert_eq!(sink.take(), vec![changed(0, 0)]);

    // What changes nothing tells nothing.
    move_up(&collection, "gone", &sink).unwrap();
    move_to(&collection, "gone", Role::Text, &sink).unwrap();
    place_piece(&collection, "gone", Role::Text, 0, &sink).unwrap();
    remove_role(&collection, Role::Text, &sink).unwrap();
    assert_eq!(sink.take(), Vec::<CoreEvent>::new());
}

#[test]
fn with_two_context_pieces_and_one_text_piece_remove_all_removes_three_and_lists_none() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    let sink = RecordingSink::default();
    add(&collection, piece("c1", "Mail", "Inbox"), AT, &sink).unwrap();
    add(&collection, piece("c2", "Mail", "Inbox"), AT + 1, &sink).unwrap();
    add_as(
        &collection,
        piece("t1", "Mail", "Inbox"),
        Role::Text,
        AT + 2,
        &sink,
    )
    .unwrap();
    sink.take();
    let shown = listing(Some(&collection));
    assert_eq!((shown.text.len(), shown.context.len()), (1, 2));
    let after = remove_all(&collection, &sink).unwrap();
    assert!(after.text.is_empty() && after.context.is_empty());
    assert_eq!(sink.take(), vec![changed(0, 0)]);
}

/// A dictation whose post-processing failed gives its text pieces back
/// while another one may already record: that one's pill counts the free
/// pieces, so it has to hear of them. One that used them up tells the
/// tallies left; one that took none tells nothing.
#[test]
fn text_pieces_given_back_tell_the_window_and_the_pill() {
    let (collection, _) = FakeFile::default().load();
    let sink = RecordingSink::default();
    add_as(
        &collection,
        piece("a text piece", "Mail", "Inbox"),
        Role::Text,
        AT,
        &sink,
    )
    .unwrap();
    sink.take();
    let outcomes = [
        Outcome::Failed,
        Outcome::Cancelled,
        Outcome::PostProcessingWithoutResult,
    ];
    for outcome in outcomes {
        let taken = collection.take_at_end(false).text;
        assert_eq!(collection.free_tallies().text.pieces, 0, "{outcome:?}");
        dictation_over(&collection, &taken, outcome, &sink);
        assert_eq!(collection.free_tallies().text.pieces, 1, "{outcome:?}");
        assert_eq!(
            sink.take(),
            vec![changed_both((1, 12), (0, 0))],
            "{outcome:?}"
        );
    }
    // A dictation that took nothing tells nothing.
    let first = collection.take_at_end(false).text;
    let none = collection.take_at_end(false).text;
    assert!(none.is_empty());
    dictation_over(&collection, &none, Outcome::Failed, &sink);
    assert_eq!(sink.take(), Vec::new());
    // Used up: the tallies left, once.
    dictation_over(&collection, &first, Outcome::Inserted, &sink);
    assert_eq!(sink.take(), vec![changed_both((0, 0), (0, 0))]);
}
