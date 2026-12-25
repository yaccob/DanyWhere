use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::context_collection::tests::{piece, FakeFile, AT};
use crate::context_collection::{
    Added, ContextCollection, Moved, Opened, Removed, Role, Tallies, Tally,
};

fn add(collection: &ContextCollection, text: &str, role: Role, at: i64) -> String {
    match collection
        .add_as(piece(text, "Mail", "Inbox"), role, at)
        .expect("added")
    {
        Added::Piece { piece, .. } => {
            assert_eq!(piece.role, role, "the summary names the role");
            piece.id
        }
        Added::Blank { .. } => panic!("not added"),
    }
}

/// Each role's texts, in its order.
fn order(collection: &ContextCollection) -> (Vec<String>, Vec<String>) {
    let pieces = collection.pieces();
    let of = |role| {
        pieces
            .iter()
            .filter(|p| p.role == role)
            .map(|p| p.text.clone())
            .collect()
    };
    (of(Role::Text), of(Role::Context))
}

fn strings(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|t| t.to_string()).collect()
}

/// A collection with text t1, t2, t3 and context c1, c2, interleaved.
fn five(file: &FakeFile) -> (ContextCollection, Vec<String>) {
    let (collection, _) = file.load();
    let ids = vec![
        add(&collection, "t1", Role::Text, AT),
        add(&collection, "c1", Role::Context, AT + 1),
        add(&collection, "t2", Role::Text, AT + 2),
        add(&collection, "c2", Role::Context, AT + 3),
        add(&collection, "t3", Role::Text, AT + 4),
    ];
    (collection, ids)
}

// ---- the file ---------------------------------------------------------------

/// A file as this build wrote it before there were two roles (the version
/// after 0.10.1, which had no collection yet).
const TODAYS_FILE: &str = r#"{
  "version": 1,
  "pieces": [
    {
      "id": "1a2b3c4d5e6f7081",
      "text": "Meeting at the harbour at eight.",
      "app_name": "Mail",
      "app_id": "com.apple.mail",
      "window_title": "Re: Saturday",
      "taken_at_ms": 1797000000000
    },
    {
      "id": "92a3b4c5d6e7f809",
      "text": "  List: ropes, lantern\n",
      "app_name": "Notes",
      "taken_at_ms": 1797000001000
    },
    {
      "id": "0b1c2d3e4f506172",
      "text": "third",
      "taken_at_ms": 1797000002000
    }
  ]
}"#;

#[test]
fn a_stored_piece_without_a_role_is_context_and_nothing_is_put_in() {
    let file = FakeFile::holding(TODAYS_FILE.as_bytes());
    let (collection, opened) = file.load();
    assert_eq!(opened, Opened::Read { pieces: 3 });
    assert!(collection.pieces().iter().all(|p| p.role == Role::Context));
    assert!(collection.text_pieces().is_empty());
    assert_eq!(collection.context_pieces().len(), 3);
    assert_eq!(collection.tallies().text, Tally::default());
}

#[test]
fn todays_file_is_written_again_byte_for_byte() {
    let file = FakeFile::holding(TODAYS_FILE.as_bytes());
    let (collection, _) = file.load();
    let middle = collection.pieces()[1].id.clone();
    // Two changes that end where they began, each written.
    assert!(matches!(
        collection.move_down(&middle).unwrap(),
        Moved::Piece { .. }
    ));
    assert!(matches!(
        collection.move_up(&middle).unwrap(),
        Moved::Piece { .. }
    ));
    assert_eq!(file.state().writes, 2);
    assert_eq!(
        String::from_utf8(file.bytes().unwrap()).unwrap(),
        TODAYS_FILE
    );
}

#[test]
fn the_last_release_had_no_file_and_a_context_piece_is_stored_as_before() {
    // 0.10.1 kept no collection: the start finds no file.
    let file = FakeFile::default();
    let (collection, opened) = file.load();
    assert_eq!(opened, Opened::Fresh);
    collection.add(piece("ctx", "Mail", "Inbox"), AT).unwrap();
    let stored: Value = serde_json::from_slice(&file.bytes().unwrap()).unwrap();
    assert_eq!(stored["version"], json!(1));
    assert!(stored["pieces"][0].get("role").is_none());
    assert_eq!(collection.pieces()[0].role, Role::Context);
}

#[test]
fn a_text_piece_is_stored_with_its_role_and_read_again() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    let id = add(&collection, "text", Role::Text, AT);
    let stored: Value = serde_json::from_slice(&file.bytes().unwrap()).unwrap();
    assert_eq!(stored["pieces"][0]["role"], json!("text"));
    let (again, _) = file.load();
    assert_eq!(again.pieces()[0].id, id);
    assert_eq!(again.pieces()[0].role, Role::Text);
}

/// A piece as the build before this one reads it: no role among its fields.
#[derive(Serialize, Deserialize)]
struct PieceBeforeRoles {
    id: String,
    text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    app_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    app_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    window_title: Option<String>,
    taken_at_ms: i64,
    #[serde(flatten)]
    other: Map<String, Value>,
}

#[test]
fn the_build_before_still_reads_a_file_with_text_pieces_and_keeps_their_role() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    add(&collection, "context", Role::Context, AT);
    add(&collection, "text", Role::Text, AT + 1);
    let stored: Value = serde_json::from_slice(&file.bytes().unwrap()).unwrap();
    let pieces: Vec<PieceBeforeRoles> =
        serde_json::from_value(stored["pieces"].clone()).expect("the older build reads it");
    assert_eq!(pieces.len(), 2);
    assert!(pieces[0].other.is_empty());
    assert_eq!(pieces[1].other.get("role"), Some(&json!("text")));
    // And writes it again with the role, which this build reads.
    let back = serde_json::to_value(&pieces).unwrap();
    assert_eq!(back[1]["role"], json!("text"));
}

#[test]
fn a_piece_with_a_role_this_build_doesnt_know_is_left_out() {
    let bytes = serde_json::to_vec(&json!({
        "version": 1,
        "pieces": [
            {"id": "a", "text": "ctx", "taken_at_ms": AT},
            {"id": "b", "text": "unknown", "taken_at_ms": AT, "role": "image"},
            {"id": "c", "text": "txt", "taken_at_ms": AT, "role": "text"},
        ],
    }))
    .unwrap();
    let file = FakeFile::holding(&bytes);
    let (collection, opened) = file.load();
    assert_eq!(
        opened,
        Opened::Partly {
            kept: 2,
            dropped: 1
        }
    );
    assert_eq!(order(&collection), (strings(&["txt"]), strings(&["ctx"])));
}

// ---- moving -----------------------------------------------------------------

#[test]
fn a_piece_moved_to_the_other_role_goes_to_its_end() {
    let file = FakeFile::default();
    let (collection, ids) = five(&file);
    let moved = collection.move_to(&ids[0], Role::Context).unwrap();
    match moved {
        Moved::Piece { piece, left } => {
            assert_eq!(piece.id, ids[0]);
            assert_eq!(piece.role, Role::Context);
            assert_eq!(
                left.text,
                Tally {
                    pieces: 2,
                    chars: 4
                }
            );
            assert_eq!(
                left.context,
                Tally {
                    pieces: 3,
                    chars: 6
                }
            );
        }
        Moved::Nothing { .. } => panic!("not moved"),
    }
    assert_eq!(
        order(&collection),
        (strings(&["t2", "t3"]), strings(&["c1", "c2", "t1"]))
    );
    let back = collection.move_to(&ids[1], Role::Text).unwrap();
    assert!(matches!(back, Moved::Piece { .. }));
    assert_eq!(
        order(&collection),
        (strings(&["t2", "t3", "c1"]), strings(&["c2", "t1"]))
    );
    // On the disk too.
    assert_eq!(order(&file.load().0), order(&collection));
}

#[test]
fn moving_to_the_role_it_has_or_an_unknown_id_changes_nothing() {
    let file = FakeFile::default();
    let (collection, ids) = five(&file);
    let writes = file.state().writes;
    for moved in [
        collection.move_to(&ids[0], Role::Text).unwrap(),
        collection.move_to("gone", Role::Context).unwrap(),
        collection.move_up("gone").unwrap(),
        collection.move_down("gone").unwrap(),
    ] {
        assert_eq!(
            moved,
            Moved::Nothing {
                left: collection.tallies()
            }
        );
    }
    assert_eq!(file.state().writes, writes);
}

#[test]
fn up_and_down_move_within_the_role_past_the_other_roles_pieces() {
    let file = FakeFile::default();
    let (collection, ids) = five(&file);
    // t2 up: ahead of t1.
    assert!(matches!(
        collection.move_up(&ids[2]).unwrap(),
        Moved::Piece { .. }
    ));
    assert_eq!(
        order(&collection),
        (strings(&["t2", "t1", "t3"]), strings(&["c1", "c2"]))
    );
    // t2 down twice: behind t1, then behind t3.
    collection.move_down(&ids[2]).unwrap();
    collection.move_down(&ids[2]).unwrap();
    assert_eq!(
        order(&collection),
        (strings(&["t1", "t3", "t2"]), strings(&["c1", "c2"]))
    );
    // c1 down: behind c2.
    collection.move_down(&ids[1]).unwrap();
    assert_eq!(
        order(&collection),
        (strings(&["t1", "t3", "t2"]), strings(&["c2", "c1"]))
    );
    assert_eq!(order(&file.load().0), order(&collection));
}

#[test]
fn the_first_doesnt_move_up_and_the_last_doesnt_move_down() {
    let file = FakeFile::default();
    let (collection, ids) = five(&file);
    let writes = file.state().writes;
    assert!(matches!(
        collection.move_up(&ids[0]).unwrap(),
        Moved::Nothing { .. }
    ));
    assert!(matches!(
        collection.move_down(&ids[4]).unwrap(),
        Moved::Nothing { .. }
    ));
    assert!(matches!(
        collection.move_up(&ids[1]).unwrap(),
        Moved::Nothing { .. }
    ));
    assert!(matches!(
        collection.move_down(&ids[3]).unwrap(),
        Moved::Nothing { .. }
    ));
    assert_eq!(file.state().writes, writes);
}

#[test]
fn a_piece_placed_by_dragging_lands_at_that_place_in_either_role() {
    let file = FakeFile::default();
    let (collection, ids) = five(&file);
    // t3 to the text's top.
    assert!(matches!(
        collection.place(&ids[4], Role::Text, 0).unwrap(),
        Moved::Piece { .. }
    ));
    assert_eq!(
        order(&collection),
        (strings(&["t3", "t1", "t2"]), strings(&["c1", "c2"]))
    );
    // t1 between c1 and c2.
    collection.place(&ids[0], Role::Context, 1).unwrap();
    assert_eq!(
        order(&collection),
        (strings(&["t3", "t2"]), strings(&["c1", "t1", "c2"]))
    );
    // c2 to the text's end, by an index past it.
    collection.place(&ids[3], Role::Text, 99).unwrap();
    assert_eq!(
        order(&collection),
        (strings(&["t3", "t2", "c2"]), strings(&["c1", "t1"]))
    );
    // Down within the context: t1 behind c1 is index 1 once it left.
    collection.place(&ids[1], Role::Context, 1).unwrap();
    assert_eq!(
        order(&collection),
        (strings(&["t3", "t2", "c2"]), strings(&["t1", "c1"]))
    );
    assert_eq!(order(&file.load().0), order(&collection));
}

#[test]
fn a_piece_placed_where_it_is_or_into_an_empty_role_and_unknown_ids() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    let only = add(&collection, "t1", Role::Text, AT);
    let writes = file.state().writes;
    assert!(matches!(
        collection.place(&only, Role::Text, 0).unwrap(),
        Moved::Nothing { .. }
    ));
    assert!(matches!(
        collection.place(&only, Role::Text, 7).unwrap(),
        Moved::Nothing { .. }
    ));
    assert!(matches!(
        collection.place("gone", Role::Context, 0).unwrap(),
        Moved::Nothing { .. }
    ));
    assert_eq!(file.state().writes, writes);
    // Into the context, which has none.
    collection.place(&only, Role::Context, 3).unwrap();
    assert_eq!(order(&collection), (strings(&[]), strings(&["t1"])));
    file.state().write_fails = true;
    assert!(collection.place(&only, Role::Text, 0).is_err());
    assert_eq!(order(&collection), (strings(&[]), strings(&["t1"])));
}

#[test]
fn a_move_that_cant_be_written_leaves_everything_as_it_was() {
    let file = FakeFile::default();
    let (collection, ids) = five(&file);
    let before = collection.pieces();
    file.state().write_fails = true;
    assert!(collection.move_to(&ids[0], Role::Context).is_err());
    assert!(collection.move_up(&ids[2]).is_err());
    assert!(collection.remove_role(Role::Text).is_err());
    assert!(collection.pieces() == before);
}

// ---- removing ---------------------------------------------------------------

#[test]
fn removing_one_role_leaves_the_other() {
    let file = FakeFile::default();
    let (collection, _) = five(&file);
    match collection.remove_role(Role::Text).unwrap() {
        Removed::Pieces { removed, left, .. } => {
            let texts: Vec<_> = removed.iter().map(|p| (p.chars, p.role)).collect();
            assert_eq!(texts, [(2, Role::Text); 3]);
            assert_eq!(
                left,
                Tallies {
                    text: Tally::default(),
                    context: Tally {
                        pieces: 2,
                        chars: 4
                    },
                }
            );
        }
        Removed::Nothing { .. } => panic!("nothing removed"),
    }
    assert_eq!(order(&collection), (vec![], strings(&["c1", "c2"])));
    // Nothing of that role left: nothing changes.
    let writes = file.state().writes;
    assert!(matches!(
        collection.remove_role(Role::Text).unwrap(),
        Removed::Nothing { .. }
    ));
    assert_eq!(file.state().writes, writes);
    // The last role's last piece takes the file with it.
    collection.remove_role(Role::Context).unwrap();
    assert_eq!(file.bytes(), None);
}

#[test]
fn the_newest_of_all_goes_whichever_role_it_has_and_wherever_it_was_moved() {
    let file = FakeFile::default();
    let (collection, ids) = five(&file);
    // t3, the newest, moved up: it is still the newest.
    collection.move_up(&ids[4]).unwrap();
    match collection.remove_newest().unwrap() {
        Removed::Pieces { removed, left, .. } => {
            assert_eq!(removed[0].id, ids[4]);
            assert_eq!(removed[0].role, Role::Text);
            assert_eq!(left.text.pieces, 2);
        }
        Removed::Nothing { .. } => panic!("nothing removed"),
    }
    // Then c2, a context piece.
    match collection.remove_newest().unwrap() {
        Removed::Pieces { removed, .. } => assert_eq!(removed[0].id, ids[3]),
        Removed::Nothing { .. } => panic!("nothing removed"),
    }
}

#[test]
fn the_newest_is_the_piece_taken_last_wherever_it_was_moved() {
    let file = FakeFile::default();
    let (collection, ids) = five(&file);
    collection.move_up(&ids[4]).unwrap();
    assert!(collection.newest_is("t3"));
    assert!(!collection.newest_is("c2"));
    collection.move_to(&ids[4], Role::Context).unwrap();
    assert!(collection.newest_is("t3"));
}

#[test]
fn removing_all_takes_both_roles() {
    let file = FakeFile::default();
    let (collection, _) = five(&file);
    match collection.remove_all().unwrap() {
        Removed::Pieces { removed, left, .. } => {
            assert_eq!(removed.len(), 5);
            assert_eq!(left, Tallies::default());
        }
        Removed::Nothing { .. } => panic!("nothing removed"),
    }
    assert_eq!(file.bytes(), None);
}

#[test]
fn moves_and_additions_from_many_threads_lose_none() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    let collection = Arc::new(collection);
    let first: Vec<String> = (0..40)
        .map(|index| {
            add(
                &collection,
                &format!("first {index}"),
                Role::Context,
                AT + index,
            )
        })
        .collect();
    let mover = {
        let collection = collection.clone();
        let first = first.clone();
        std::thread::spawn(move || {
            for id in &first {
                collection.move_to(id, Role::Text).unwrap();
                collection.move_up(id).unwrap();
            }
        })
    };
    let adders: Vec<_> = (0..4)
        .map(|thread| {
            let collection = collection.clone();
            std::thread::spawn(move || {
                for index in 0..20 {
                    let role = if index % 2 == 0 {
                        Role::Text
                    } else {
                        Role::Context
                    };
                    add(
                        &collection,
                        &format!("added {thread} {index}"),
                        role,
                        AT + 100,
                    );
                }
            })
        })
        .collect();
    mover.join().unwrap();
    for adder in adders {
        adder.join().unwrap();
    }
    let tallies = collection.tallies();
    assert_eq!(tallies.text.pieces, 40 + 40);
    assert_eq!(tallies.context.pieces, 40);
    assert_eq!(file.load().0.tallies(), tallies);
}
