use super::*;
use crate::collected_context::ContextPiece;
use crate::surface::testing::{RecordingSurface, SurfaceCall};

/// A collection holding `pieces` of these lengths, or one that can't be
/// read (`fails`).
struct Collection {
    lengths: Mutex<Vec<usize>>,
    /// The text pieces' lengths.
    text: Mutex<Vec<usize>>,
    /// How many of the text pieces a running dictation reserved, the first
    /// ones.
    reserved: Mutex<usize>,
    fails: bool,
}

impl Collection {
    fn holding(lengths: &[usize]) -> Self {
        Self {
            lengths: Mutex::new(lengths.to_vec()),
            text: Mutex::new(Vec::new()),
            reserved: Mutex::new(0),
            fails: false,
        }
    }

    fn unreadable() -> Self {
        Self {
            lengths: Mutex::new(vec![12, 30]),
            text: Mutex::new(vec![5]),
            reserved: Mutex::new(0),
            fails: true,
        }
    }

    fn tally_now(&self) -> Tallies {
        let of = |lengths: &[usize]| Tally {
            pieces: lengths.len(),
            chars: lengths.iter().sum(),
        };
        Tallies {
            text: of(&self.text.lock().unwrap()),
            context: of(&self.lengths.lock().unwrap()),
        }
    }

    /// A context piece added, as the shortcut does it; the tallies the
    /// event carries.
    fn add(&self, chars: usize) -> Tallies {
        self.lengths.lock().unwrap().push(chars);
        self.tally_now()
    }

    /// A text piece added.
    fn add_text(&self, chars: usize) -> Tallies {
        self.text.lock().unwrap().push(chars);
        self.tally_now()
    }

    fn remove_newest(&self) -> Tallies {
        self.lengths.lock().unwrap().pop();
        self.tally_now()
    }

    fn remove_all(&self) -> Tallies {
        self.lengths.lock().unwrap().clear();
        self.text.lock().unwrap().clear();
        self.tally_now()
    }
}

impl CollectedPieces for Collection {
    fn context_pieces(&self) -> Result<Vec<ContextPiece>, String> {
        if self.fails {
            return Err("the collection's lock is gone".to_string());
        }
        Ok(self
            .lengths
            .lock()
            .unwrap()
            .iter()
            .map(|&chars| ContextPiece {
                text: "x".repeat(chars),
                app: None,
            })
            .collect())
    }

    fn tally(&self) -> Result<Tally, String> {
        if self.fails {
            return Err("the collection's lock is gone".to_string());
        }
        Ok(self.tally_now().context)
    }

    fn tallies(&self) -> Result<Tallies, String> {
        if self.fails {
            return Err("the collection's lock is gone".to_string());
        }
        Ok(self.tally_now())
    }

    fn free_tallies(&self) -> Result<Tallies, String> {
        let mut tallies = self.tallies()?;
        let text = self.text.lock().unwrap();
        let free = &text[(*self.reserved.lock().unwrap()).min(text.len())..];
        tallies.text = Tally {
            pieces: free.len(),
            chars: free.iter().sum(),
        };
        Ok(tallies)
    }
}

/// The pill with context pieces only.
fn shown(pieces: u32, chars: u32, goes: bool) -> SurfaceCall {
    SurfaceCall::DictationPieces(Some(DictationPieces {
        text: None,
        context: Some(PiecesSign {
            pieces,
            chars,
            goes,
        }),
    }))
}

/// The pill with `text` pieces and characters and `context` ones.
fn both(text: Option<(u32, u32)>, context: Option<(u32, u32, bool)>) -> SurfaceCall {
    SurfaceCall::DictationPieces(Some(DictationPieces {
        text: text.map(|(pieces, chars)| PiecesSign {
            pieces,
            chars,
            goes: true,
        }),
        context: context.map(|(pieces, chars, goes)| PiecesSign {
            pieces,
            chars,
            goes,
        }),
    }))
}

const NONE: SurfaceCall = SurfaceCall::DictationPieces(None);

#[test]
fn the_pill_shows_the_pieces_at_the_start_and_each_change_while_it_records() {
    let surface = RecordingSurface::default();
    let pill = CollectedPill::default();
    let collection = Collection::holding(&[500, 700]);
    pill.begin(&surface, 7, &collection, true);
    assert_eq!(surface.take(), vec![shown(2, 1200, true)]);

    pill.changed(&surface, collection.add(34));
    pill.changed(&surface, collection.remove_newest());
    pill.changed(&surface, collection.remove_newest());
    pill.changed(&surface, collection.remove_all());
    assert_eq!(
        surface.take(),
        vec![
            shown(3, 1234, true),
            shown(2, 1200, true),
            shown(1, 500, true),
            NONE
        ]
    );

    // A piece collected into an empty collection while it records.
    pill.changed(&surface, collection.add(5));
    assert_eq!(surface.take(), vec![shown(1, 5, true)]);
}

#[test]
fn without_pieces_the_pill_shows_none_from_the_start() {
    let surface = RecordingSurface::default();
    let pill = CollectedPill::default();
    pill.begin(&surface, 1, &Collection::holding(&[]), true);
    pill.begin(&surface, 2, &crate::context_collection::NoCollection, false);
    assert_eq!(surface.take(), vec![NONE, NONE]);
}

#[test]
fn from_the_recordings_end_the_pill_keeps_what_the_dictation_took() {
    let surface = RecordingSurface::default();
    let pill = CollectedPill::default();
    let collection = Collection::holding(&[40]);
    pill.begin(&surface, 3, &collection, true);
    surface.take();
    let taken = collection.add(60);
    pill.changed(&surface, taken);
    pill.decide(&surface, 3, true, Some(taken));
    assert_eq!(
        surface.take(),
        vec![shown(2, 100, true), shown(2, 100, true)]
    );

    // Presses while it is transcribed and post-processed change the
    // collection, not this dictation's pill.
    pill.changed(&surface, collection.add(8000));
    pill.changed(&surface, collection.remove_all());
    assert!(surface.take().is_empty());
}

#[test]
fn the_end_decides_whether_the_pieces_go_along() {
    let surface = RecordingSurface::default();
    let pill = CollectedPill::default();
    let collection = Collection::holding(&[10, 20]);
    // Expected to go along at the start, ended with a shortcut that
    // doesn't send them.
    pill.begin(&surface, 4, &collection, true);
    pill.decide(&surface, 4, false, Some(collection.tally_now()));
    assert_eq!(
        surface.take(),
        vec![shown(2, 30, true), shown(2, 30, false)]
    );
    // And the other way round.
    pill.begin(&surface, 5, &collection, false);
    pill.decide(&surface, 5, true, Some(collection.tally_now()));
    assert_eq!(
        surface.take(),
        vec![shown(2, 30, false), shown(2, 30, true)]
    );
}

#[test]
fn a_cut_for_an_instruction_changes_the_state_and_the_number_stays_live() {
    let surface = RecordingSurface::default();
    let pill = CollectedPill::default();
    let collection = Collection::holding(&[10]);
    pill.begin(&surface, 6, &collection, false);
    // The instruction key's end sends them.
    pill.decide(&surface, 6, true, None);
    // The instruction is recorded: a piece added still shows.
    pill.changed(&surface, collection.add(5));
    // Its end.
    pill.decide(&surface, 6, true, Some(collection.tally_now()));
    pill.changed(&surface, collection.add(5));
    assert_eq!(
        surface.take(),
        vec![
            shown(1, 10, false),
            shown(1, 10, true),
            shown(2, 15, true),
            shown(2, 15, true)
        ]
    );
}

#[test]
fn two_dictations_in_a_row_each_show_their_own_pieces() {
    let surface = RecordingSurface::default();
    let pill = CollectedPill::default();
    let collection = Collection::holding(&[300]);
    pill.begin(&surface, 1, &collection, true);
    pill.decide(&surface, 1, true, Some(collection.tally_now()));
    // Between them, a piece is added: the first dictation's pill stays.
    pill.changed(&surface, collection.add(900));
    assert_eq!(
        surface.take(),
        vec![shown(1, 300, true), shown(1, 300, true)]
    );
    // The second starts with both.
    pill.begin(&surface, 2, &collection, true);
    assert_eq!(surface.take(), vec![shown(2, 1200, true)]);
    // The first, still post-processing, decides late: not over the
    // second's pill.
    pill.decide(
        &surface,
        1,
        false,
        Some(Tallies {
            text: Tally::default(),
            context: Tally {
                pieces: 1,
                chars: 300,
            },
        }),
    );
    assert!(surface.take().is_empty());
    // The second's pill stays live.
    pill.changed(&surface, collection.remove_newest());
    assert_eq!(surface.take(), vec![shown(1, 300, true)]);
}

#[test]
fn a_cancelled_dictations_pill_no_longer_follows_the_collection() {
    let surface = RecordingSurface::default();
    let pill = CollectedPill::default();
    let collection = Collection::holding(&[42]);
    pill.begin(&surface, 9, &collection, true);
    pill.cancel();
    pill.changed(&surface, collection.add(1));
    assert_eq!(surface.take(), vec![shown(1, 42, true)]);
    // The next dictation counts afresh.
    pill.begin(&surface, 10, &collection, true);
    assert_eq!(surface.take(), vec![shown(2, 43, true)]);
}

#[test]
fn a_collection_that_cannot_be_read_shows_nothing_and_the_dictation_goes_on() {
    let surface = RecordingSurface::default();
    let pill = CollectedPill::default();
    pill.begin(&surface, 11, &Collection::unreadable(), true);
    assert_eq!(surface.take(), vec![NONE]);
    // Its end still decides, with what it took: nothing.
    pill.decide(&surface, 11, true, Some(Tallies::default()));
    assert_eq!(surface.take(), vec![NONE]);
}

#[test]
fn a_change_before_any_dictation_shows_nothing() {
    let surface = RecordingSurface::default();
    let pill = CollectedPill::default();
    pill.changed(
        &surface,
        Tallies {
            text: Tally {
                pieces: 1,
                chars: 4,
            },
            context: Tally {
                pieces: 3,
                chars: 30,
            },
        },
    );
    pill.decide(&surface, 0, true, None);
    assert!(surface.take().is_empty());
}

#[test]
fn the_pill_carries_numbers_only() {
    let context_only = |pieces, chars| Tallies {
        text: Tally::default(),
        context: Tally { pieces, chars },
    };
    let shown = DictationPieces::of(context_only(2, 1200), false).unwrap();
    let json = serde_json::to_value(shown).unwrap();
    assert_eq!(
        json,
        serde_json::json!({
            "text": null,
            "context": { "pieces": 2, "chars": 1200, "goes": false }
        })
    );
    assert_eq!(DictationPieces::of(Tallies::default(), true), None);
    // Counts past u32 read as its largest.
    let huge = DictationPieces::of(context_only(1, usize::MAX), true).unwrap();
    assert_eq!(huge.context.unwrap().chars, u32::MAX);
}

#[test]
fn text_pieces_get_a_sign_of_their_own_which_goes_in_whatever_the_end_says() {
    let surface = RecordingSurface::default();
    let pill = CollectedPill::default();
    let collection = Collection::holding(&[]);
    collection.add_text(1240);
    pill.begin(&surface, 21, &collection, false);
    assert_eq!(surface.take(), vec![both(Some((1, 1240)), None)]);
    // Context added while it records: both signs; the context stays behind
    // at this end, the text never does.
    pill.changed(&surface, collection.add(8900));
    pill.changed(&surface, collection.add_text(312));
    assert_eq!(
        surface.take(),
        vec![
            both(Some((1, 1240)), Some((1, 8900, false))),
            both(Some((2, 1552)), Some((1, 8900, false))),
        ]
    );
    // The end takes the two text pieces and goes along with the context.
    pill.decide(&surface, 21, true, Some(collection.tally_now()));
    assert_eq!(
        surface.take(),
        vec![both(Some((2, 1552)), Some((1, 8900, true)))]
    );
    // Once it ended, a text piece added belongs to the next dictation.
    pill.changed(&surface, collection.add_text(9));
    assert!(surface.take().is_empty());
    // The context removed by the next dictation's start: the text alone.
    collection.remove_newest();
    pill.begin(&surface, 22, &collection, true);
    assert_eq!(surface.take(), vec![both(Some((3, 1561)), None)]);
    // Both emptied: nothing.
    pill.changed(&surface, collection.remove_all());
    assert_eq!(surface.take(), vec![NONE]);
}

#[test]
fn the_tally_of_pieces_counts_characters_not_bytes() {
    let pieces = vec![
        ContextPiece {
            text: "Grüße".to_string(),
            app: Some("Post".to_string()),
        },
        ContextPiece {
            text: "日本語".to_string(),
            app: None,
        },
    ];
    assert_eq!(
        tally_of(&pieces),
        Tally {
            pieces: 2,
            chars: 8
        }
    );
}

#[test]
fn the_next_dictation_counts_no_text_piece_a_running_one_took() {
    let surface = RecordingSurface::default();
    let pill = CollectedPill::default();
    let collection = Collection::holding(&[]);
    collection.add_text(40);
    collection.add_text(7);
    *collection.reserved.lock().unwrap() = 1;
    pill.begin(&surface, 3, &collection, true);
    assert_eq!(
        surface.take(),
        vec![SurfaceCall::DictationPieces(Some(DictationPieces {
            text: Some(PiecesSign {
                pieces: 1,
                chars: 7,
                goes: true
            }),
            context: None,
        }))]
    );
    // All text pieces taken by the running one: no sign.
    *collection.reserved.lock().unwrap() = 2;
    pill.begin(&surface, 4, &collection, true);
    assert_eq!(surface.take(), vec![NONE]);
}
