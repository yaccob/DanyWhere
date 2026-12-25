use super::*;

use std::sync::{Arc, Mutex, PoisonError};

use serde_json::json;

/// Words that stand in every text and window title of these tests, and
/// that no Debug output, error or reason may hold.
pub(super) const MARKERS: [&str; 3] = ["quokkamarker", "pangolinmarker", "axolotlmarker"];

pub(super) const AT: i64 = 1_797_000_000_000;

/// What the fake file holds and how it behaves.
#[derive(Default)]
pub(super) struct FakeState {
    pub(super) bytes: Option<Vec<u8>>,
    /// The reason a read fails with, if it does.
    pub(super) read_fails: Option<String>,
    pub(super) write_fails: bool,
    pub(super) set_aside_fails: bool,
    /// What was set aside, in order, and is still there.
    pub(super) set_aside: Vec<Vec<u8>>,
    pub(super) writes: usize,
    pub(super) removes: usize,
    /// Removing what was set aside fails.
    pub(super) aside_stays: bool,
    /// Counting what was set aside fails.
    pub(super) aside_uncountable: bool,
}

/// The file as a port, shared with the test that looks at it.
#[derive(Clone, Default)]
pub(super) struct FakeFile(Arc<Mutex<FakeState>>);

impl FakeFile {
    pub(super) fn holding(bytes: &[u8]) -> Self {
        let file = Self::default();
        file.state().bytes = Some(bytes.to_vec());
        file
    }

    pub(super) fn state(&self) -> std::sync::MutexGuard<'_, FakeState> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn bytes(&self) -> Option<Vec<u8>> {
        self.state().bytes.clone()
    }

    fn json(&self) -> Option<Value> {
        self.bytes()
            .map(|bytes| serde_json::from_slice(&bytes).expect("the file is JSON"))
    }

    pub(super) fn load(&self) -> (ContextCollection, Opened) {
        ContextCollection::load(Box::new(self.clone()))
    }
}

impl CollectionFile for FakeFile {
    fn read(&self) -> Result<Option<Vec<u8>>, String> {
        let state = self.state();
        match &state.read_fails {
            Some(reason) => Err(reason.clone()),
            None => Ok(state.bytes.clone()),
        }
    }

    fn write(&self, bytes: &[u8]) -> Result<(), String> {
        let mut state = self.state();
        if state.write_fails {
            return Err("the disk is full".to_string());
        }
        state.bytes = Some(bytes.to_vec());
        state.writes += 1;
        Ok(())
    }

    fn remove(&self) -> Result<(), String> {
        let mut state = self.state();
        if state.write_fails {
            return Err("the folder is read-only".to_string());
        }
        state.bytes = None;
        state.removes += 1;
        Ok(())
    }

    fn set_aside(&self) -> Result<String, String> {
        let mut state = self.state();
        if state.set_aside_fails {
            return Err("permission denied".to_string());
        }
        let bytes = state.bytes.take().unwrap_or_default();
        state.set_aside.push(bytes);
        Ok("/data/collected_context.unreadable-20261215-101500.json".to_string())
    }

    fn remove_set_aside(&self) -> Result<usize, String> {
        let mut state = self.state();
        if state.aside_stays {
            return Err("the folder is read-only".to_string());
        }
        Ok(std::mem::take(&mut state.set_aside).len())
    }

    fn count_set_aside(&self) -> Result<usize, String> {
        let state = self.state();
        if state.aside_uncountable {
            return Err("the folder can't be listed".to_string());
        }
        Ok(state.set_aside.len())
    }
}

pub(super) fn piece(text: &str, app: &str, title: &str) -> NewPiece {
    NewPiece {
        text: text.to_string(),
        app_name: Some(app.to_string()),
        app_id: Some(format!("org.example.{}", app.to_lowercase())),
        window_title: Some(title.to_string()),
    }
}

fn added(outcome: Result<Added, CollectionError>) -> PieceSummary {
    match outcome.expect("added") {
        Added::Piece { piece, .. } => piece,
        Added::Blank { .. } => panic!("not added"),
    }
}

fn stored(collection: &ContextCollection) -> Value {
    serde_json::to_value(collection.pieces()).unwrap()
}

/// Fails when `text` holds one of the markers.
pub(super) fn assert_no_marker(what: &str, text: &str) {
    for marker in MARKERS {
        assert!(!text.contains(marker), "{what} holds {marker}: {text}");
    }
}

/// The three pieces of the first test, as stored.
fn three_pieces(ids: &[String]) -> Vec<Value> {
    vec![
        json!({
            "id": ids[0],
            "text": "The quokkamarker report is due on Friday.",
            "app_name": "Mail",
            "app_id": "org.example.mail",
            "window_title": "Re: pangolinmarker budget",
            "taken_at_ms": AT,
        }),
        json!({
            "id": ids[1],
            "text": "  Lunch at the axolotlmarker café?\n",
            "app_name": "Chat",
            "app_id": "org.example.chat",
            "window_title": "Brigitte Okafor",
            "taken_at_ms": AT + 1000,
        }),
        json!({
            "id": ids[2],
            "text": "quokkamarker",
            "app_name": "Notes",
            "app_id": "org.example.notes",
            "window_title": "pangolinmarker",
            "taken_at_ms": AT + 2000,
        }),
    ]
}

fn add_three(collection: &ContextCollection) -> Vec<Result<Added, CollectionError>> {
    vec![
        collection.add(
            piece(
                "The quokkamarker report is due on Friday.",
                "Mail",
                "Re: pangolinmarker budget",
            ),
            AT,
        ),
        collection.add(
            piece(
                "  Lunch at the axolotlmarker café?\n",
                "Chat",
                "Brigitte Okafor",
            ),
            AT + 1000,
        ),
        collection.add(piece("quokkamarker", "Notes", "pangolinmarker"), AT + 2000),
    ]
}

/// What is left when every piece is context.
fn in_context(context: Tally) -> Tallies {
    Tallies {
        text: Tally::default(),
        context,
    }
}

fn ids_of(outcomes: &[Result<Added, CollectionError>]) -> Vec<String> {
    outcomes
        .iter()
        .map(|outcome| added(outcome.clone()).id)
        .collect()
}

fn file_with(pieces: &[Value]) -> Value {
    json!({ "version": 1, "pieces": pieces })
}

// ---- 1: adding and removing ------------------------------------------------

#[test]
fn add_three_then_remove_the_newest_one_by_its_id_and_all() {
    let file = FakeFile::default();
    let (collection, opened) = file.load();
    assert_eq!(opened, Opened::Fresh);
    assert_eq!(file.bytes(), None, "nothing written while nothing is held");

    let outcomes = add_three(&collection);
    let ids = ids_of(&outcomes);
    let all = three_pieces(&ids);
    let lengths = [41, 35, 12];
    let mut chars = 0;
    for (index, outcome) in outcomes.iter().enumerate() {
        chars += lengths[index];
        let app = ["Mail", "Chat", "Notes"][index];
        assert_eq!(
            outcome,
            &Ok(Added::Piece {
                piece: PieceSummary {
                    id: ids[index].clone(),
                    app_name: Some(app.to_string()),
                    chars: lengths[index],
                    role: Role::Context,
                },
                left: in_context(Tally {
                    pieces: index + 1,
                    chars,
                }),
            })
        );
    }
    assert_eq!(stored(&collection), json!(all));
    assert_eq!(file.json(), Some(file_with(&all)));
    assert_eq!(
        collection.tally(),
        Tally {
            pieces: 3,
            chars: 88
        }
    );

    assert_eq!(
        collection.remove_newest(),
        Ok(Removed::Pieces {
            removed: vec![PieceSummary {
                id: ids[2].clone(),
                app_name: Some("Notes".to_string()),
                chars: 12,
                role: Role::Context,
            }],
            left: in_context(Tally {
                pieces: 2,
                chars: 76
            }),
            removal: 1,
        })
    );
    assert_eq!(stored(&collection), json!(all[..2]));
    assert_eq!(file.json(), Some(file_with(&all[..2])));

    assert_eq!(
        collection.remove(&ids[0]),
        Ok(Removed::Pieces {
            removed: vec![PieceSummary {
                id: ids[0].clone(),
                app_name: Some("Mail".to_string()),
                chars: 41,
                role: Role::Context,
            }],
            left: in_context(Tally {
                pieces: 1,
                chars: 35
            }),
            removal: 2,
        })
    );
    assert_eq!(stored(&collection), json!([all[1]]));
    assert_eq!(file.json(), Some(file_with(&all[1..2])));

    collection
        .add(
            piece("Second quokkamarker note", "Notes", "Draft"),
            AT + 3000,
        )
        .unwrap();
    let newest = collection.pieces()[1].id.clone();
    assert_eq!(
        collection.remove_all(),
        Ok(Removed::Pieces {
            removed: vec![
                PieceSummary {
                    id: ids[1].clone(),
                    app_name: Some("Chat".to_string()),
                    chars: 35,
                    role: Role::Context,
                },
                PieceSummary {
                    id: newest,
                    app_name: Some("Notes".to_string()),
                    chars: 24,
                    role: Role::Context,
                },
            ],
            left: Tallies::default(),
            removal: 3,
        })
    );
    assert_eq!(stored(&collection), json!([]));
    assert_eq!(file.bytes(), None, "the file goes with the last piece");
    assert_eq!(file.state().removes, 1);
}

#[test]
fn a_text_of_white_space_only_is_not_added_and_nothing_is_written() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    collection
        .add(piece("quokkamarker", "Mail", "Inbox"), AT)
        .unwrap();
    let before = file.bytes();
    for blank in ["", " ", "\n\r\n\t", "\u{3000}\u{2028}\u{a0}"] {
        assert_eq!(
            collection.add(piece(blank, "Mail", "Inbox"), AT + 1),
            Ok(Added::Blank {
                left: in_context(Tally {
                    pieces: 1,
                    chars: 12
                })
            }),
            "{blank:?}"
        );
    }
    assert_eq!(collection.pieces().len(), 1);
    assert_eq!(file.bytes(), before);
    assert_eq!(file.state().writes, 1);
}

#[test]
fn a_text_is_kept_exactly_and_the_same_text_twice_makes_two_pieces() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    let text = "\u{200b} \tquokkamarker \r\n\u{0}";
    let first = added(collection.add(piece(text, "Mail", "Inbox"), AT));
    let second = added(collection.add(piece(text, "Mail", "Inbox"), AT));
    assert_ne!(first.id, second.id);
    let pieces = collection.pieces();
    assert_eq!(pieces.len(), 2);
    assert!(pieces.iter().all(|piece| piece.text == text));
    assert_eq!(first.chars, text.chars().count());
}

#[test]
fn a_piece_without_application_or_title_is_kept_as_it_came() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    let outcome = collection.add(
        NewPiece {
            text: "quokkamarker".to_string(),
            ..NewPiece::default()
        },
        AT,
    );
    let id = added(outcome).id;
    assert_eq!(
        file.json(),
        Some(file_with(&[json!({
            "id": id,
            "text": "quokkamarker",
            "taken_at_ms": AT,
        })]))
    );
}

#[test]
fn removing_from_nothing_or_an_id_that_is_gone_changes_nothing_and_says_so() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    assert_eq!(
        collection.remove_newest(),
        Ok(Removed::Nothing {
            left: Tallies::default()
        })
    );
    assert_eq!(
        collection.remove_all(),
        Ok(Removed::Nothing {
            left: Tallies::default()
        })
    );
    let id = added(collection.add(piece("quokkamarker", "Mail", "Inbox"), AT)).id;
    collection.remove(&id).unwrap();
    collection
        .add(piece("axolotlmarker", "Mail", "Inbox"), AT)
        .unwrap();
    let before = file.bytes();
    let writes = file.state().writes;
    let removes = file.state().removes;
    for gone in [id.as_str(), "", "no-such-id"] {
        assert_eq!(
            collection.remove(gone),
            Ok(Removed::Nothing {
                left: in_context(Tally {
                    pieces: 1,
                    chars: 13
                })
            })
        );
    }
    assert_eq!(file.bytes(), before);
    assert_eq!(file.state().writes, writes);
    assert_eq!(file.state().removes, removes);
}

#[test]
fn the_requests_pieces_are_the_texts_with_their_applications_in_order() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    add_three(&collection);
    collection
        .add(
            NewPiece {
                text: "no application".to_string(),
                ..NewPiece::default()
            },
            AT,
        )
        .unwrap();
    assert_eq!(
        collection.context_pieces(),
        vec![
            ContextPiece {
                text: "The quokkamarker report is due on Friday.".to_string(),
                app: Some("Mail".to_string()),
            },
            ContextPiece {
                text: "  Lunch at the axolotlmarker café?\n".to_string(),
                app: Some("Chat".to_string()),
            },
            ContextPiece {
                text: "quokkamarker".to_string(),
                app: Some("Notes".to_string()),
            },
            ContextPiece {
                text: "no application".to_string(),
                app: None,
            },
        ]
    );
}

#[test]
fn a_length_counts_characters_not_bytes() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    let summary = added(collection.add(piece("äö😀\u{0}", "Mail", "Inbox"), AT));
    assert_eq!(summary.chars, 4);
}

// ---- 2: the next start -----------------------------------------------------

#[test]
fn the_next_start_has_the_same_pieces_and_a_new_piece_a_new_id() {
    let file = FakeFile::default();
    let (first, _) = file.load();
    add_three(&first);
    first.remove_newest().unwrap();
    let held = first.pieces();
    drop(first);

    let (second, opened) = file.load();
    assert_eq!(opened, Opened::Read { pieces: 2 });
    assert_eq!(second.pieces(), held);
    for _ in 0..50 {
        let id = added(second.add(piece("quokkamarker", "Mail", "Inbox"), AT)).id;
        let pieces = second.pieces();
        assert_eq!(
            pieces.iter().filter(|piece| piece.id == id).count(),
            1,
            "{id}"
        );
    }
}

#[test]
fn two_pieces_of_a_file_with_one_id_get_two_ids() {
    let file = FakeFile::holding(
        &serde_json::to_vec(&file_with(&[
            json!({ "id": "a1", "text": "quokkamarker one", "taken_at_ms": AT }),
            json!({ "id": "a1", "text": "quokkamarker two", "taken_at_ms": AT }),
        ]))
        .unwrap(),
    );
    let (collection, _) = file.load();
    let pieces = collection.pieces();
    assert_eq!(pieces.len(), 2);
    assert_eq!(pieces[0].id, "a1");
    assert_ne!(pieces[1].id, "a1");
    assert_eq!(pieces[1].text, "quokkamarker two");
    collection.remove("a1").unwrap();
    assert_eq!(collection.pieces()[0].text, "quokkamarker two");
}

// ---- 6: writing fails ------------------------------------------------------

#[test]
fn a_change_that_cant_be_written_leaves_everything_as_it_was() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    add_three(&collection);
    let pieces = collection.pieces();
    let bytes = file.bytes();
    file.state().write_fails = true;

    let errors = vec![
        collection
            .add(piece("axolotlmarker new", "Mail", "pangolinmarker"), AT)
            .unwrap_err(),
        collection.remove_newest().unwrap_err(),
        collection.remove(&pieces[0].id).unwrap_err(),
        collection.remove_all().unwrap_err(),
    ];
    for error in &errors {
        assert!(matches!(error, CollectionError::NotWritten(_)), "{error:?}");
        assert_no_marker("the error", &error.to_string());
        assert_no_marker("the error's Debug", &format!("{error:?}"));
        assert!(
            error.to_string().contains("the disk is full")
                || error.to_string().contains("read-only")
        );
    }
    assert_eq!(collection.pieces(), pieces, "in memory as before");
    assert_eq!(collection.tally().pieces, 3);
    assert_eq!(file.bytes(), bytes, "on the disk as before");

    file.state().write_fails = false;
    collection.remove_newest().unwrap();
    assert_eq!(collection.pieces(), pieces[..2]);
    assert_eq!(
        file.json(),
        Some(file_with(
            &three_pieces(&[
                pieces[0].id.clone(),
                pieces[1].id.clone(),
                pieces[2].id.clone(),
            ])[..2]
        ))
    );
}

#[test]
fn removing_the_last_piece_when_the_file_cant_go_keeps_it() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    collection
        .add(piece("quokkamarker", "Mail", "Inbox"), AT)
        .unwrap();
    file.state().write_fails = true;
    assert!(collection.remove_newest().is_err());
    assert_eq!(collection.tally().pieces, 1);
    assert!(file.bytes().is_some());
    file.state().write_fails = false;
    assert!(matches!(
        collection.remove_newest(),
        Ok(Removed::Pieces { .. })
    ));
    assert_eq!(file.bytes(), None);
}

// ---- 7: a file that can't be read as a whole -------------------------------

#[test]
fn a_damaged_piece_among_three_is_left_out_and_the_others_stay_in_order() {
    let file = FakeFile::holding(
        &serde_json::to_vec(&file_with(&[
            json!({ "id": "a1", "text": "first quokkamarker", "taken_at_ms": AT }),
            json!({ "id": "a2", "text": 7, "taken_at_ms": "axolotlmarker" }),
            json!({ "id": "a3", "text": "third pangolinmarker", "taken_at_ms": AT }),
        ]))
        .unwrap(),
    );
    let (collection, opened) = file.load();
    assert_eq!(
        opened,
        Opened::Partly {
            kept: 2,
            dropped: 1
        }
    );
    assert_no_marker("what opening found", &format!("{opened:?}"));
    let texts: Vec<String> = collection.pieces().into_iter().map(|p| p.text).collect();
    assert_eq!(texts, ["first quokkamarker", "third pangolinmarker"]);
    assert!(file.state().set_aside.is_empty());
}

#[test]
fn pieces_that_are_no_objects_or_lack_a_text_are_left_out() {
    for damaged in [
        json!("quokkamarker"),
        json!(null),
        json!([1, 2]),
        json!({ "id": "a2", "taken_at_ms": AT }),
        json!({ "text": "quokkamarker", "taken_at_ms": AT }),
        json!({ "id": "a2", "text": "quokkamarker" }),
        json!({ "id": "a2", "text": "quokkamarker", "taken_at_ms": AT, "app_name": 5 }),
    ] {
        let file = FakeFile::holding(
            &serde_json::to_vec(&file_with(&[
                json!({ "id": "a1", "text": "kept", "taken_at_ms": AT }),
                damaged.clone(),
            ]))
            .unwrap(),
        );
        let (collection, opened) = file.load();
        assert_eq!(
            opened,
            Opened::Partly {
                kept: 1,
                dropped: 1
            },
            "{damaged}"
        );
        assert_eq!(collection.pieces()[0].text, "kept");
    }
}

#[test]
fn a_file_nothing_can_be_read_from_is_set_aside_and_the_collection_starts_empty() {
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("no JSON", b"quokkamarker, not JSON at all".to_vec()),
        (
            "cut off",
            br#"{"version": 1, "pieces": [{"id": "a1", "text": "quokkamar"#.to_vec(),
        ),
        ("empty", Vec::new()),
        ("no UTF-8", vec![0xff, 0xfe, 0x00, 0x7b]),
        ("a list", b"[\"quokkamarker\"]".to_vec()),
        ("no pieces", br#"{"version": 1}"#.to_vec()),
        ("pieces no list", br#"{"pieces": "quokkamarker"}"#.to_vec()),
        (
            "every piece damaged",
            br#"{"pieces": [{"text": "quokkamarker"}, 3]}"#.to_vec(),
        ),
    ];
    for (name, bytes) in cases {
        let file = FakeFile::holding(&bytes);
        let (collection, opened) = file.load();
        match &opened {
            Opened::SetAside { place, reason } => {
                assert!(place.contains("unreadable"), "{name}");
                assert_no_marker(name, reason);
            }
            other => panic!("{name}: {other:?}"),
        }
        assert_no_marker(name, &format!("{opened:?}"));
        assert_eq!(collection.pieces(), Vec::new(), "{name}");
        assert_eq!(
            file.state().set_aside,
            vec![bytes.clone()],
            "{name}: kept whole"
        );
        assert_eq!(file.bytes(), None, "{name}");

        collection
            .add(piece("axolotlmarker", "Mail", "Inbox"), AT)
            .unwrap();
        assert_eq!(file.json().unwrap()["pieces"].as_array().unwrap().len(), 1);
    }
}

#[test]
fn a_file_that_cant_be_set_aside_blocks_every_change_and_stays() {
    let bytes = b"quokkamarker, not JSON".to_vec();
    let file = FakeFile::holding(&bytes);
    file.state().set_aside_fails = true;
    let (collection, opened) = file.load();
    let Opened::Blocked { reason } = &opened else {
        panic!("{opened:?}");
    };
    assert!(reason.contains("permission denied"), "{reason}");
    assert_no_marker("the reason", reason);
    let error = collection
        .add(piece("axolotlmarker", "Mail", "pangolinmarker"), AT)
        .unwrap_err();
    assert!(matches!(error, CollectionError::Blocked(_)));
    assert_no_marker("the error", &error.to_string());
    assert_eq!(file.bytes(), Some(bytes));
    assert_eq!(file.state().writes, 0);
}

#[test]
fn a_file_that_cant_be_opened_is_neither_overwritten_nor_removed() {
    let bytes = serde_json::to_vec(&file_with(&[json!({
        "id": "a1", "text": "quokkamarker", "taken_at_ms": AT
    })]))
    .unwrap();
    let file = FakeFile::holding(&bytes);
    file.state().read_fails = Some("permission denied".to_string());
    let (collection, opened) = file.load();
    assert_eq!(
        opened,
        Opened::Blocked {
            reason: "permission denied".to_string()
        }
    );
    assert_eq!(collection.pieces(), Vec::new());
    let error = collection
        .add(piece("axolotlmarker", "Mail", "Inbox"), AT)
        .unwrap_err();
    assert!(matches!(error, CollectionError::Blocked(_)), "{error:?}");
    // Nothing to remove in memory: says so, and touches nothing.
    assert!(matches!(
        collection.remove_all(),
        Ok(Removed::Nothing { .. })
    ));
    assert_eq!(file.bytes(), Some(bytes));
    assert!(file.state().set_aside.is_empty());
    let state = file.state();
    assert_eq!(state.writes + state.removes, 0);
}

// ---- 8: unknown fields -----------------------------------------------------

#[test]
fn unknown_fields_of_the_file_and_of_a_piece_survive_a_load_and_a_write() {
    let file = FakeFile::holding(
        &serde_json::to_vec(&json!({
            "version": 2,
            "sync": { "device": "laptop" },
            "pieces": [{
                "id": "a1",
                "text": "quokkamarker",
                "taken_at_ms": AT,
                "language": "de",
                "source": { "kind": "selection" },
            }],
        }))
        .unwrap(),
    );
    let (collection, opened) = file.load();
    assert_eq!(opened, Opened::Read { pieces: 1 });
    assert_no_marker("Debug", &format!("{:?}", collection.pieces()));
    let id = added(collection.add(piece("axolotlmarker", "Chat", "Inbox"), AT + 1)).id;
    assert_eq!(
        file.json(),
        Some(json!({
            "version": 2,
            "sync": { "device": "laptop" },
            "pieces": [
                {
                    "id": "a1",
                    "text": "quokkamarker",
                    "taken_at_ms": AT,
                    "language": "de",
                    "source": { "kind": "selection" },
                },
                {
                    "id": id,
                    "text": "axolotlmarker",
                    "app_name": "Chat",
                    "app_id": "org.example.chat",
                    "window_title": "Inbox",
                    "taken_at_ms": AT + 1,
                },
            ],
        }))
    );
}

// ---- 9: no text in Debug or errors ------------------------------------------

#[test]
fn no_debug_output_holds_a_text_or_a_window_title() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    let new = piece("quokkamarker axolotlmarker", "Mail", "pangolinmarker");
    assert_no_marker("NewPiece", &format!("{new:?}"));
    let outcome = collection.add(new, AT);
    assert_no_marker("Added", &format!("{outcome:?}"));
    let pieces = collection.pieces();
    assert_no_marker("CollectedPiece", &format!("{pieces:?} {pieces:#?}"));
    assert!(format!("{pieces:?}").contains("26"), "the length may show");
    assert_no_marker(
        "ContextPiece",
        &format!("{:?}", collection.context_pieces()),
    );
    assert_no_marker("Removed", &format!("{:?}", collection.remove_newest()));
}

// ---- concurrency -----------------------------------------------------------

#[test]
fn changes_from_many_threads_run_one_after_the_other() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    let collection = Arc::new(collection);
    let threads: Vec<_> = (0..16)
        .map(|thread| {
            let collection = collection.clone();
            std::thread::spawn(move || {
                for index in 0..20 {
                    collection
                        .add(
                            piece(&format!("quokkamarker {thread} {index}"), "Mail", "Inbox"),
                            AT,
                        )
                        .unwrap();
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    assert_eq!(collection.tally().pieces, 320);
    let in_file = file.json().unwrap()["pieces"].as_array().unwrap().len();
    assert_eq!(in_file, 320);
    let mut ids: Vec<String> = collection.pieces().into_iter().map(|p| p.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 320);
}

// ---- clear: what the settings' "Remove All" removes ------------------------

#[test]
fn clearing_removes_every_piece_with_the_file() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    let ids = ids_of(&add_three(&collection));
    assert_eq!(collection.unreadable(), None);
    let cleared = collection.clear().unwrap();
    assert_eq!(
        cleared,
        Cleared {
            pieces: vec![
                PieceSummary {
                    id: ids[0].clone(),
                    app_name: Some("Mail".to_string()),
                    chars: 41,
                    role: Role::Context,
                },
                PieceSummary {
                    id: ids[1].clone(),
                    app_name: Some("Chat".to_string()),
                    chars: 35,
                    role: Role::Context,
                },
                PieceSummary {
                    id: ids[2].clone(),
                    app_name: Some("Notes".to_string()),
                    chars: 12,
                    role: Role::Context,
                },
            ],
            files: 0,
            removal: Some(1),
        }
    );
    assert!(cleared.changed());
    assert_eq!(collection.pieces(), Vec::new());
    assert_eq!(file.bytes(), None);
    assert_eq!(file.state().removes, 1);
}

#[test]
fn clearing_nothing_changes_nothing() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    let cleared = collection.clear().unwrap();
    assert_eq!(cleared, Cleared::default());
    assert!(!cleared.changed());
    let state = file.state();
    assert_eq!(state.writes + state.removes, 0);
}

#[test]
fn clearing_after_a_file_was_set_aside_removes_it_too() {
    let file = FakeFile::holding(b"quokkamarker, not JSON");
    let (collection, opened) = file.load();
    assert!(matches!(opened, Opened::SetAside { .. }), "{opened:?}");
    assert_eq!(collection.unreadable(), Some(Unreadable::SetAside));
    collection
        .add(piece("axolotlmarker", "Mail", "Inbox"), AT)
        .unwrap();
    let cleared = collection.clear().unwrap();
    assert_eq!(cleared.pieces.len(), 1);
    assert_eq!(cleared.files, 1);
    assert_eq!(collection.unreadable(), None);
    assert!(file.state().set_aside.is_empty(), "the file set aside went");
    assert_eq!(file.bytes(), None);
    // Without pieces it is a change all the same.
    let file = FakeFile::holding(b"quokkamarker, not JSON");
    let (collection, _) = file.load();
    let cleared = collection.clear().unwrap();
    assert_eq!(
        cleared,
        Cleared {
            pieces: Vec::new(),
            files: 1,
            removal: None,
        }
    );
    assert!(cleared.changed());
    assert_eq!(collection.unreadable(), None);
}

#[test]
fn clearing_a_file_that_couldnt_be_opened_removes_it_and_ends_the_block() {
    let bytes = serde_json::to_vec(&file_with(&[json!({
        "id": "a1", "text": "quokkamarker", "taken_at_ms": AT
    })]))
    .unwrap();
    let file = FakeFile::holding(&bytes);
    file.state().read_fails = Some("permission denied".to_string());
    let (collection, _) = file.load();
    assert_eq!(collection.unreadable(), Some(Unreadable::Blocked));
    let cleared = collection.clear().unwrap();
    assert_eq!(
        cleared,
        Cleared {
            pieces: Vec::new(),
            files: 1,
            removal: None,
        }
    );
    assert_eq!(file.bytes(), None, "the file that couldn't be opened went");
    assert_eq!(collection.unreadable(), None);
    // The collection takes pieces again, into a new file.
    collection
        .add(piece("axolotlmarker", "Mail", "Inbox"), AT)
        .unwrap();
    assert_eq!(file.json().unwrap()["version"], json!(FILE_VERSION));
    assert_eq!(file.json().unwrap()["pieces"].as_array().unwrap().len(), 1);
}

#[test]
fn clearing_that_cant_remove_a_file_says_why_and_keeps_the_rest() {
    // The blocked file can't go: it stays, and so does the block.
    let file = FakeFile::holding(b"quokkamarker");
    file.state().read_fails = Some("permission denied".to_string());
    let (collection, _) = file.load();
    file.state().write_fails = true;
    let error = collection.clear().unwrap_err();
    assert!(matches!(error, CollectionError::NotWritten(_)), "{error:?}");
    assert_no_marker("the error", &error.to_string());
    assert_eq!(file.bytes(), Some(b"quokkamarker".to_vec()));
    assert_eq!(collection.unreadable(), Some(Unreadable::Blocked));
    // The file set aside can't go: the pieces stay as they were.
    let file = FakeFile::holding(b"quokkamarker, not JSON");
    let (collection, _) = file.load();
    collection
        .add(piece("axolotlmarker", "Mail", "pangolinmarker"), AT)
        .unwrap();
    file.state().aside_stays = true;
    let error = collection.clear().unwrap_err();
    assert_no_marker("the error", &error.to_string());
    assert_eq!(collection.pieces().len(), 1);
    assert_eq!(file.json().unwrap()["pieces"].as_array().unwrap().len(), 1);
    assert_eq!(collection.unreadable(), Some(Unreadable::SetAside));
}

#[test]
fn a_file_an_earlier_run_set_aside_shows_after_the_next_start_until_cleared() {
    // An earlier run set a file aside; this run starts without a file.
    let file = FakeFile::default();
    file.state()
        .set_aside
        .push(b"quokkamarker, not JSON".to_vec());
    let (collection, opened) = file.load();
    assert_eq!(opened, Opened::Fresh);
    assert_eq!(collection.unreadable(), Some(Unreadable::SetAside));

    let cleared = collection.clear().unwrap();
    assert_eq!(
        cleared,
        Cleared {
            pieces: Vec::new(),
            files: 1,
            removal: None,
        }
    );
    assert!(file.state().set_aside.is_empty());
    assert_eq!(collection.unreadable(), None);
}

#[test]
fn a_file_an_earlier_run_set_aside_shows_beside_pieces_read_whole() {
    let bytes = serde_json::to_vec(&file_with(&[json!({
        "id": "a1", "text": "axolotlmarker", "taken_at_ms": AT
    })]))
    .unwrap();
    let file = FakeFile::holding(&bytes);
    file.state().set_aside.push(b"quokkamarker".to_vec());
    let (collection, opened) = file.load();
    assert_eq!(opened, Opened::Read { pieces: 1 });
    assert_eq!(collection.unreadable(), Some(Unreadable::SetAside));
}

#[test]
fn files_set_aside_that_cant_be_counted_show_nothing() {
    let file = FakeFile::default();
    file.state().set_aside.push(b"quokkamarker".to_vec());
    file.state().aside_uncountable = true;
    let (collection, opened) = file.load();
    assert_eq!(opened, Opened::Fresh);
    assert_eq!(collection.unreadable(), None);
}
