use std::sync::Arc;

use crate::context_collection::tests::{assert_no_marker, piece, FakeFile, AT};
use crate::context_collection::{
    dictation_parts, dictation_text, join_parts, Added, CollectedPiece, ContextCollection,
    MarkedDisabled, Outcome, PartKind, Role, SpokenPart, Tally, TextPart, TextPieces,
};

/// When the recording of these tests starts, and when it ends.
const START: i64 = AT + 10_000;
const END: i64 = AT + 20_000;

fn spoken(text: &str) -> Vec<SpokenPart> {
    vec![SpokenPart {
        text: text.to_string(),
        from_ms: START,
    }]
}

fn add(collection: &ContextCollection, text: &str, role: Role, at: i64) -> String {
    match collection
        .add_as(piece(text, "Mail", "Inbox"), role, at)
        .expect("added")
    {
        Added::Piece { piece, .. } => piece.id,
        Added::Blank { .. } => panic!("not added"),
    }
}

fn text_piece(text: &str, at: i64) -> CollectedPiece {
    CollectedPiece {
        id: format!("{at:016x}"),
        text: text.to_string(),
        app_name: None,
        app_id: None,
        window_title: None,
        taken_at_ms: at,
        role: Role::Text,
        disabled: false,
        other: Default::default(),
    }
}

fn texts(collection: &ContextCollection) -> Vec<(String, Role)> {
    collection
        .pieces()
        .into_iter()
        .map(|piece| (piece.text, piece.role))
        .collect()
}

// ---- the order of the text --------------------------------------------------

#[test]
fn without_text_pieces_what_was_spoken_comes_out_byte_for_byte() {
    for said in [
        "Hello world.",
        " Hello world.\n",
        "",
        "  ",
        "Zeile eins\n\nZeile zwei  ",
    ] {
        assert_eq!(dictation_text(&[], &spoken(said)), said, "{said:?}");
    }
    assert_eq!(dictation_text(&[], &[]), "");
}

#[test]
fn a_piece_collected_before_the_recording_comes_before_what_was_spoken() {
    let pieces = [text_piece("Dear Ms Okafor,", AT)];
    assert_eq!(
        dictation_text(&pieces, &spoken("thank you for the report.")),
        "Dear Ms Okafor,\n\nthank you for the report."
    );
}

#[test]
fn a_piece_collected_during_the_recording_comes_after_what_was_spoken() {
    let pieces = [text_piece("Kind regards, Wiebke", START + 3_000)];
    assert_eq!(
        dictation_text(&pieces, &spoken("See you on Friday.")),
        "See you on Friday.\n\nKind regards, Wiebke"
    );
    // Collected in the very moment the recording started, before anything
    // was spoken: before it.
    let at_start = [text_piece("Kind regards, Wiebke", START)];
    assert_eq!(
        dictation_text(&at_start, &spoken("See you on Friday.")),
        "Kind regards, Wiebke\n\nSee you on Friday."
    );
}

#[test]
fn pieces_before_and_during_go_around_what_was_spoken_in_their_order() {
    let pieces = [
        text_piece("one", AT),
        text_piece("two", AT + 1),
        text_piece("four", START + 1),
        text_piece("five", START + 2),
    ];
    assert_eq!(
        dictation_text(&pieces, &spoken("three.")),
        "one\n\ntwo\n\nthree.\n\nfour\n\nfive"
    );
}

#[test]
fn white_space_at_a_pieces_ends_goes_and_inside_it_stays() {
    let pieces = [text_piece(
        "\n\t  First line\n\n   indented  second\t \n",
        AT,
    )];
    assert_eq!(
        dictation_text(&pieces, &spoken("  and what I said. \n")),
        "First line\n\n   indented  second\n\nand what I said."
    );
}

#[test]
fn nothing_spoken_gives_the_pieces_alone_without_empty_lines_around() {
    let pieces = [
        text_piece("A mail to translate.", AT),
        text_piece("PS", AT + 5),
    ];
    for said in ["", "   ", "\n"] {
        assert_eq!(
            dictation_text(&pieces, &spoken(said)),
            "A mail to translate.\n\nPS",
            "{said:?}"
        );
    }
    assert_eq!(dictation_text(&pieces, &[]), "A mail to translate.\n\nPS");
}

#[test]
fn several_spoken_parts_take_the_pieces_collected_between_them() {
    // What a later card hands in: the recording cut where a piece came.
    let parts = vec![
        SpokenPart {
            text: "First sentence.".to_string(),
            from_ms: START,
        },
        SpokenPart {
            text: "Second sentence.".to_string(),
            from_ms: START + 5_000,
        },
    ];
    let pieces = [
        text_piece("before", AT),
        text_piece("between", START + 4_000),
        text_piece("after", START + 6_000),
    ];
    assert_eq!(
        dictation_text(&pieces, &parts),
        "before\n\nFirst sentence.\n\nbetween\n\nSecond sentence.\n\nafter"
    );
}

#[test]
fn within_the_same_span_the_collections_order_counts_not_the_time() {
    // The person moved the later piece up: it stays ahead.
    let pieces = [text_piece("later", AT + 5), text_piece("earlier", AT)];
    assert_eq!(
        dictation_text(&pieces, &spoken("spoken")),
        "later\n\nearlier\n\nspoken"
    );
}

// ---- what stands between two parts ------------------------------------------

fn at_parts(said: &[(&str, i64)]) -> Vec<SpokenPart> {
    said.iter()
        .map(|(text, from_ms)| SpokenPart {
            text: (*text).to_string(),
            from_ms: *from_ms,
        })
        .collect()
}

#[test]
fn a_short_piece_in_the_middle_of_a_sentence_stays_in_that_sentence() {
    let said = at_parts(&[
        ("Ich schicke dir", START),
        ("morgen früh zurück.", START + 4_000),
    ]);
    let pieces = [text_piece("den Vertrag vom 3. März", START + 4_000)];
    assert_eq!(
        dictation_text(&pieces, &said),
        "Ich schicke dir den Vertrag vom 3. März morgen früh zurück."
    );
}

#[test]
fn a_piece_after_a_closed_sentence_stands_between_empty_lines() {
    for end in [
        ".", "!", "?", ":", ";", "。", "！", "？", "؟", "।", ".\"", "?»", "。」",
    ] {
        let said = at_parts(&[
            (&format!("Hier ist der Absatz{end}"), START),
            ("Was meinst du?", START + 4_000),
        ]);
        let pieces = [text_piece("Der Vertrag läuft bis März", START + 4_000)];
        assert_eq!(
            dictation_text(&pieces, &said),
            format!("Hier ist der Absatz{end}\n\nDer Vertrag läuft bis März\n\nWas meinst du?"),
            "{end:?}"
        );
    }
}

#[test]
fn a_sentence_closed_inside_german_quotes_is_closed() {
    // German quotes close with “ and ‘ („Ja.“, ‚Ja.‘), which open a quote
    // in English.
    for end in ["„Ja.“", "‚Ja.‘"] {
        let said = at_parts(&[
            (&format!("Er sagte {end}"), START),
            ("Weiter.", START + 4_000),
        ]);
        let pieces = [text_piece("Zitat", START + 4_000)];
        assert_eq!(
            dictation_text(&pieces, &said),
            format!("Er sagte {end}\n\nZitat\n\nWeiter."),
            "{end:?}"
        );
    }
}

#[test]
fn a_part_that_breaks_off_with_an_ellipsis_or_opens_with_a_spanish_mark_is_still_open() {
    // "..." and "…" where the model's run broke off at the cut; "¡" and
    // "¿" open a sentence.
    for end in ["...", "…", "…\"", " ¿", " ¡"] {
        let said = at_parts(&[
            (&format!("Ich schicke dir{end}"), START),
            ("morgen zurück.", START + 4_000),
        ]);
        let pieces = [text_piece("den Vertrag", START + 4_000)];
        assert_eq!(
            dictation_text(&pieces, &said),
            format!(
                "Ich schicke dir{} den Vertrag morgen zurück.",
                end.trim_end()
            ),
            "{end:?}"
        );
    }
}

#[test]
fn a_long_piece_or_one_with_a_line_break_is_a_passage_also_in_a_sentence() {
    let said = at_parts(&[("Lies bitte", START), ("und sag mir was.", START + 4_000)]);
    let long = "Wort ".repeat(60);
    for piece in [long.trim(), "Zeile eins\nZeile zwei"] {
        let pieces = [text_piece(piece, START + 4_000)];
        assert_eq!(
            dictation_text(&pieces, &said),
            format!("Lies bitte\n\n{piece}\n\nund sag mir was."),
        );
    }
}

#[test]
fn two_short_pieces_in_a_row_in_a_sentence_both_stay_in_it() {
    let said = at_parts(&[("Grüße an", START), ("von mir.", START + 6_000)]);
    let pieces = [
        text_piece("Wiebke", START + 4_000),
        text_piece("und Jakob", START + 6_000),
    ];
    assert_eq!(
        dictation_text(&pieces, &said),
        "Grüße an Wiebke und Jakob von mir."
    );
}

#[test]
fn a_short_piece_at_the_very_end_of_an_open_sentence_ends_it() {
    let pieces = [text_piece("Jakob Schmidt", START + 3_000)];
    assert_eq!(
        dictation_text(&pieces, &spoken("Mein Name ist")),
        "Mein Name ist Jakob Schmidt"
    );
}

#[test]
fn a_piece_before_anything_was_spoken_opens_no_sentence() {
    let pieces = [text_piece("Liebe Frau Okafor", START)];
    assert_eq!(
        dictation_text(&pieces, &spoken("danke für den Bericht")),
        "Liebe Frau Okafor\n\ndanke für den Bericht"
    );
}

#[test]
fn the_parts_say_what_each_is_in_their_order() {
    let said = at_parts(&[("Erstens", START), ("zweitens.", START + 4_000)]);
    let pieces = [
        text_piece(" vorher ", AT),
        text_piece("mitten", START + 4_000),
    ];
    let parts = dictation_parts(&pieces, &said);
    assert_eq!(
        parts,
        vec![
            TextPart {
                kind: PartKind::Piece { app: None },
                text: "vorher".to_string()
            },
            TextPart {
                kind: PartKind::Spoken,
                text: "Erstens".to_string()
            },
            TextPart {
                kind: PartKind::Piece { app: None },
                text: "mitten".to_string()
            },
            TextPart {
                kind: PartKind::Spoken,
                text: "zweitens.".to_string()
            },
        ]
    );
    assert_eq!(join_parts(&parts), "vorher\n\nErstens mitten zweitens.");
}

#[test]
fn a_model_s_parts_are_joined_by_the_same_rule() {
    // What a language model gives back, one entry per part.
    let parts = [
        TextPart {
            kind: PartKind::Spoken,
            text: "I'm sending you".to_string(),
        },
        TextPart {
            kind: PartKind::Piece {
                app: Some("Mail".to_string()),
            },
            text: "the contract of 3 March".to_string(),
        },
        TextPart {
            kind: PartKind::Spoken,
            text: "tomorrow.".to_string(),
        },
        TextPart {
            kind: PartKind::Spoken,
            text: "  ".to_string(),
        },
    ];
    assert_eq!(
        join_parts(&parts),
        "I'm sending you the contract of 3 March tomorrow."
    );
    let json = serde_json::to_string(&parts[1]).expect("json");
    assert_eq!(
        json,
        r#"{"kind":"piece","app":"Mail","text":"the contract of 3 March"}"#
    );
}

// ---- what a dictation takes -------------------------------------------------

#[test]
fn a_dictation_takes_the_text_pieces_only_and_a_request_the_context_only() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    add(&collection, "context one", Role::Context, AT);
    add(&collection, "text one", Role::Text, AT + 1);
    add(&collection, "context two", Role::Context, AT + 2);
    add(&collection, "text two", Role::Text, AT + 3);

    let taken = collection.text_pieces();
    let taken: Vec<&str> = taken.pieces().iter().map(|p| p.text.as_str()).collect();
    assert_eq!(taken, ["text one", "text two"]);

    let sent: Vec<String> = collection
        .context_pieces()
        .into_iter()
        .map(|p| p.text)
        .collect();
    assert_eq!(sent, ["context one", "context two"]);
}

#[test]
fn the_tally_per_role_counts_pieces_and_characters_and_what_shows_is_the_contexts() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    add(&collection, "Grüße", Role::Context, AT);
    add(&collection, "äöü", Role::Text, AT + 1);
    add(&collection, "ab", Role::Text, AT + 2);
    let tallies = collection.tallies();
    assert_eq!(
        tallies.text,
        Tally {
            pieces: 2,
            chars: 5
        }
    );
    assert_eq!(
        tallies.context,
        Tally {
            pieces: 1,
            chars: 5
        }
    );
    assert_eq!(tallies.of(Role::Text), tallies.text);
    assert_eq!(collection.tally(), tallies.context);
    use crate::context_collection::CollectedPieces;
    assert_eq!(
        CollectedPieces::tally(&collection).unwrap(),
        Tally {
            pieces: 1,
            chars: 5
        }
    );
}

// ---- disabled (`disabled`) -----------------------------------------------------

#[test]
fn inserted_or_copied_the_pieces_it_took_are_disabled_and_the_context_stays() {
    for outcome in [Outcome::Inserted, Outcome::Copied, Outcome::Kept] {
        let file = FakeFile::default();
        let (collection, _) = file.load();
        add(&collection, "context", Role::Context, AT);
        add(&collection, "text", Role::Text, AT + 1);
        let taken = collection.text_pieces();
        let gone = collection.dictation_over(&taken, outcome).unwrap();
        match gone {
            MarkedDisabled::Pieces { marked, left } => {
                assert_eq!(marked.len(), 1, "{outcome:?}");
                assert_eq!(marked[0].role, Role::Text, "{outcome:?}");
                assert_eq!(left.text, Tally::default(), "{outcome:?}");
                assert_eq!(left.context.pieces, 1, "{outcome:?}");
            }
            MarkedDisabled::Nothing { .. } => panic!("{outcome:?}: nothing marked"),
        }
        assert_eq!(
            texts(&collection),
            [
                ("context".to_string(), Role::Context),
                ("text".to_string(), Role::Text)
            ],
            "{outcome:?}: the text stays"
        );
        assert!(collection.text_pieces().is_empty(), "{outcome:?}");
        let again = file.load().0;
        assert_eq!(again.tallies().text.pieces, 0, "{outcome:?}: on the disk");
    }
}

#[test]
fn after_a_cancel_an_error_or_no_result_of_post_processing_the_pieces_stay() {
    for outcome in [
        Outcome::Cancelled,
        Outcome::Failed,
        Outcome::PostProcessingWithoutResult,
    ] {
        let file = FakeFile::default();
        let (collection, _) = file.load();
        add(&collection, "text", Role::Text, AT);
        let writes = file.state().writes;
        let taken = collection.text_pieces();
        assert!(matches!(
            collection.dictation_over(&taken, outcome).unwrap(),
            MarkedDisabled::Nothing { .. }
        ));
        assert_eq!(collection.tallies().text.pieces, 1, "{outcome:?}");
        assert_eq!(file.state().writes, writes, "{outcome:?}: nothing written");
        // The next dictation takes them again.
        assert_eq!(collection.text_pieces(), taken, "{outcome:?}");
    }
}

/// The steps of a dictation from its start to its text being in.
const STEPS: [&str; 4] = ["recording", "transcription", "post-processing", "inserting"];

#[test]
fn a_cancel_or_an_error_at_each_step_leaves_every_text_piece() {
    for outcome in [Outcome::Cancelled, Outcome::Failed] {
        for (index, step) in STEPS.iter().enumerate() {
            let case = format!("{outcome:?} while {step}");
            let file = FakeFile::default();
            let (collection, _) = file.load();
            add(&collection, "before", Role::Text, AT);
            // While the recording runs.
            add(&collection, "during", Role::Text, START + 1_000);
            // A cancel during the recording: its end took nothing yet.
            let taken = if index == 0 {
                TextPieces::default()
            } else {
                collection.text_pieces()
            };
            if index >= 1 {
                // Collected after the recording ended.
                add(&collection, "after", Role::Text, END + 1_000);
            }
            collection.dictation_over(&taken, outcome).unwrap();
            let left: Vec<String> = collection
                .text_pieces()
                .pieces()
                .iter()
                .map(|p| p.text.clone())
                .collect();
            let mut expected = vec!["before", "during"];
            if index >= 1 {
                expected.push("after");
            }
            assert_eq!(left, expected, "{case}");
        }
    }
}

#[test]
fn a_text_piece_before_during_and_after_a_recording() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    add(&collection, "Before.", Role::Text, AT);
    add(&collection, "During.", Role::Text, START + 2_000);
    // The recording ends: the dictation takes what there is.
    let taken = collection.text_pieces();
    add(&collection, "After.", Role::Text, END + 500);
    assert_eq!(
        taken.text_with(&spoken("Spoken.")),
        "Before.\n\nSpoken.\n\nDuring."
    );
    collection
        .dictation_over(&taken, Outcome::Inserted)
        .unwrap();
    // The one collected after the recording is the next dictation's.
    let next = collection.text_pieces();
    let next: Vec<&str> = next.pieces().iter().map(|p| p.text.as_str()).collect();
    assert_eq!(next, ["After."]);
}

#[test]
fn a_piece_collected_while_the_result_is_put_in_stays() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    let first = add(&collection, "Taken.", Role::Text, AT);
    let taken = collection.text_pieces();
    let _text = taken.text_with(&spoken("Spoken."));
    // Inserting: the person adds to both collections meanwhile.
    let meanwhile = add(&collection, "Meanwhile.", Role::Text, END + 100);
    let context = add(&collection, "Context meanwhile.", Role::Context, END + 120);
    match collection
        .dictation_over(&taken, Outcome::Inserted)
        .unwrap()
    {
        MarkedDisabled::Pieces { marked, .. } => {
            let ids: Vec<String> = marked.into_iter().map(|p| p.id).collect();
            assert_eq!(ids, std::slice::from_ref(&first));
        }
        MarkedDisabled::Nothing { .. } => panic!("nothing marked"),
    }
    // The new text started a new collection: what the dictation took went
    // (`disabled::mark`), rather than stay disabled beside it.
    let ids: Vec<String> = collection.pieces().into_iter().map(|p| p.id).collect();
    assert_eq!(ids, [meanwhile.clone(), context]);
    // The next dictation takes the one collected meanwhile.
    let next: Vec<String> = collection
        .text_pieces()
        .pieces()
        .iter()
        .map(|p| p.id.clone())
        .collect();
    assert_eq!(next, [meanwhile]);
}

#[test]
fn a_piece_moved_to_the_context_or_removed_meanwhile_is_not_disabled() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    let moved = add(&collection, "moved", Role::Text, AT);
    let removed = add(&collection, "removed", Role::Text, AT + 1);
    let kept = add(&collection, "disabled", Role::Text, AT + 2);
    let taken = collection.text_pieces();
    collection.move_to(&moved, Role::Context).unwrap();
    collection.remove(&removed).unwrap();
    match collection
        .dictation_over(&taken, Outcome::Inserted)
        .unwrap()
    {
        MarkedDisabled::Pieces { marked, .. } => {
            let ids: Vec<String> = marked.into_iter().map(|p| p.id).collect();
            assert_eq!(ids, [kept]);
        }
        MarkedDisabled::Nothing { .. } => panic!("nothing marked"),
    }
    assert_eq!(
        texts(&collection),
        [
            ("disabled".to_string(), Role::Text),
            ("moved".to_string(), Role::Context)
        ]
    );
    assert!(!collection.pieces()[1].disabled, "the moved one is new");
}

#[test]
fn a_dictation_without_text_pieces_changes_nothing_however_it_ends() {
    for outcome in [Outcome::Inserted, Outcome::Copied, Outcome::Failed] {
        let file = FakeFile::default();
        let (collection, _) = file.load();
        add(&collection, "context", Role::Context, AT);
        let writes = file.state().writes;
        let taken = collection.text_pieces();
        assert!(taken.is_empty());
        assert!(matches!(
            collection.dictation_over(&taken, outcome).unwrap(),
            MarkedDisabled::Nothing { .. }
        ));
        assert_eq!(file.state().writes, writes, "{outcome:?}");
        assert_eq!(collection.tally().pieces, 1, "{outcome:?}");
    }
}

/// Disabled while the file can't be written (a full disk): they count
/// as disabled in this run all the same, since their text is in and the next
/// dictation would put them in a second time; the file still holds them as
/// new for the next start, and the error says that it wasn't written.
#[test]
fn pieces_disabled_that_cant_be_written_are_disabled_for_this_run() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    add(&collection, "context", Role::Context, AT);
    add(&collection, "text", Role::Text, AT + 1);
    let taken = collection.take_at_end(false).text;
    file.state().write_fails = true;
    assert!(collection
        .dictation_over(&taken, Outcome::Inserted)
        .is_err());
    assert_eq!(collection.tallies().text.pieces, 0);
    assert!(collection.take_at_end(false).text.is_empty());
    assert_eq!(collection.tallies().context.pieces, 1);
}

// ---- two dictations ---------------------------------------------------------

/// The next dictation's pill counts only the text pieces it can still take:
/// those a running dictation reserved go to that one.
#[test]
fn the_free_tallies_leave_out_the_text_pieces_a_running_dictation_took() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    add(&collection, "erster", Role::Text, AT);
    add(&collection, "kontext", Role::Context, AT + 1);
    let first = collection.take_at_end(false).text;
    add(&collection, "zweiter!", Role::Text, END + 1);
    let free = collection.free_tallies();
    assert_eq!((free.text.pieces, free.text.chars), (1, 8));
    assert_eq!((free.context.pieces, free.context.chars), (1, 7));
    // The page and the tray still list both text pieces.
    assert_eq!(collection.tallies().text.pieces, 2);
    // Given back after a cancel: free again.
    collection
        .dictation_over(&first, Outcome::Cancelled)
        .unwrap();
    assert_eq!(collection.free_tallies().text.pieces, 2);
}

#[test]
fn a_second_dictation_gets_none_of_the_pieces_a_running_one_took() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    add(&collection, "erster", Role::Text, AT);
    let first = collection.take_at_end(false).text;
    assert_eq!(first.pieces().len(), 1);
    // Collected while the first is still put in.
    add(&collection, "zweiter", Role::Text, END + 1);
    let second = collection.take_at_end(false).text;
    let texts: Vec<&str> = second.pieces().iter().map(|p| p.text.as_str()).collect();
    assert_eq!(texts, ["zweiter"]);
    collection
        .dictation_over(&first, Outcome::Inserted)
        .unwrap();
    collection
        .dictation_over(&second, Outcome::Inserted)
        .unwrap();
    assert_eq!(collection.tallies().text.pieces, 0);
}

#[test]
fn a_cancelled_or_failed_dictation_gives_its_pieces_back() {
    for outcome in [
        Outcome::Cancelled,
        Outcome::Failed,
        Outcome::PostProcessingWithoutResult,
    ] {
        let file = FakeFile::default();
        let (collection, _) = file.load();
        add(&collection, "text", Role::Text, AT);
        let first = collection.take_at_end(false).text;
        assert!(collection.take_at_end(false).text.is_empty(), "{outcome:?}");
        collection.dictation_over(&first, outcome).unwrap();
        assert_eq!(collection.take_at_end(false).text, first, "{outcome:?}");
    }
}

#[test]
fn after_a_quit_the_file_holds_a_taken_piece_as_free() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    add(&collection, "text", Role::Text, AT);
    let taken = collection.take_at_end(false).text;
    assert_eq!(taken.pieces().len(), 1);
    drop(collection);
    let (again, _) = file.load();
    assert_eq!(again.take_at_end(false).text, taken);
}

#[test]
fn a_result_kept_in_history_disables_its_pieces() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    add(&collection, "text", Role::Text, AT);
    let taken = collection.take_at_end(false).text;
    assert!(matches!(
        collection.dictation_over(&taken, Outcome::Kept).unwrap(),
        MarkedDisabled::Pieces { .. }
    ));
    assert_eq!(collection.tallies().text.pieces, 0);
}

#[test]
fn context_and_text_are_taken_under_one_lock_so_a_moved_piece_counts_once() {
    for _ in 0..20 {
        let file = FakeFile::default();
        let (collection, _) = file.load();
        let collection = Arc::new(collection);
        let id = add(&collection, "wandert", Role::Text, AT);
        let mover = {
            let collection = collection.clone();
            let id = id.clone();
            std::thread::spawn(move || {
                for index in 0..200 {
                    let role = if index % 2 == 0 {
                        Role::Context
                    } else {
                        Role::Text
                    };
                    collection.move_to(&id, role).unwrap();
                }
            })
        };
        for _ in 0..200 {
            let taken = collection.take_at_end(true);
            let count = taken.context.len() + taken.text.pieces().len();
            // Text taken and reserved: give it back for the next look.
            collection
                .dictation_over(&taken.text, Outcome::Cancelled)
                .unwrap();
            assert_eq!(count, 1, "taken {count} times");
        }
        mover.join().unwrap();
    }
}

#[test]
fn pieces_added_while_a_dictation_disables_its_pieces_are_never_lost() {
    for _ in 0..20 {
        let file = FakeFile::default();
        let (collection, _) = file.load();
        let collection = Arc::new(collection);
        for index in 0..50 {
            add(
                &collection,
                &format!("taken {index}"),
                Role::Text,
                AT + index,
            );
        }
        let taken = collection.text_pieces();
        let adder = {
            let collection = collection.clone();
            std::thread::spawn(move || {
                for index in 0..50 {
                    add(
                        &collection,
                        &format!("new {index}"),
                        Role::Text,
                        END + index,
                    );
                }
            })
        };
        collection
            .dictation_over(&taken, Outcome::Inserted)
            .unwrap();
        adder.join().unwrap();
        let left = collection.text_pieces();
        assert_eq!(left.pieces().len(), 50);
        assert!(left.pieces().iter().all(|p| p.text.starts_with("new ")));
        assert_eq!(file.load().0.tallies().text.pieces, 50);
    }
}

#[test]
fn no_debug_output_of_a_dictations_pieces_or_spoken_parts_holds_a_text() {
    let file = FakeFile::default();
    let (collection, _) = file.load();
    collection
        .add_as(
            piece("quokkamarker", "Mail", "pangolinmarker"),
            Role::Text,
            AT,
        )
        .unwrap();
    let taken = collection.text_pieces();
    assert_no_marker("TextPieces", &format!("{taken:?}"));
    assert_no_marker(
        "SpokenPart",
        &format!("{:?}", spoken("axolotlmarker quokkamarker")),
    );
}
