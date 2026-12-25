use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::*;
use crate::context_collection::tests::{piece, FakeFile, AT, MARKERS};
use crate::context_collection::{listing, Added, Outcome, Removed};
use crate::events::testing::RecordingSink;
use crate::workflow::After;

/// A collection whose clock the test sets.
struct Setup {
    collection: ContextCollection,
    file: FakeFile,
    now: Arc<Mutex<Instant>>,
}

fn empty() -> Setup {
    let file = FakeFile::default();
    let (mut collection, _) = file.load();
    let now = Arc::new(Mutex::new(Instant::now()));
    let clock = now.clone();
    collection.clock = Box::new(move || *clock.lock().unwrap());
    Setup {
        collection,
        file,
        now,
    }
}

impl Setup {
    fn wait(&self, time: Duration) {
        *self.now.lock().unwrap() += time;
    }

    fn add(&self, text: &str, role: Role, at: i64) -> String {
        match self
            .collection
            .add_as(piece(text, "Mail", MARKERS[1]), role, at)
            .expect("added")
        {
            Added::Piece { piece, .. } => piece.id,
            Added::Blank { .. } => panic!("not added"),
        }
    }

    fn texts(&self) -> Vec<String> {
        let pieces = self.collection.pieces();
        pieces.into_iter().map(|piece| piece.text).collect()
    }

    fn back(&self, removal: u32) {
        assert!(
            matches!(
                self.collection.bring_back(removal, AT + 5_000),
                Ok(BroughtBack::Pieces { .. })
            ),
            "{removal} didn't come back"
        );
    }
}

fn number(removed: Result<Removed, CollectionError>) -> u32 {
    match removed.expect("removed") {
        Removed::Pieces { removal, .. } => removal,
        Removed::Nothing { .. } => panic!("nothing removed"),
    }
}

/// Text t1, t2 (disabled), t3 and context c1, c2, interleaved.
fn five() -> (Setup, Vec<String>) {
    let setup = empty();
    let ids = vec![
        setup.add("t1", Role::Text, AT),
        setup.add("c1", Role::Context, AT + 1),
        setup.add("t2", Role::Text, AT + 2),
        setup.add("c2", Role::Context, AT + 3),
        setup.add("t3", Role::Text, AT + 4),
    ];
    let mut state = setup.collection.lock();
    state.pieces[2].disabled = true;
    state.pieces[3]
        .other
        .insert("from_a_newer_version".into(), 7.into());
    setup.collection.store(&state).expect("written");
    drop(state);
    (setup, ids)
}

#[test]
fn every_way_to_remove_brings_back_exactly_what_was_there() {
    type Way = fn(&ContextCollection, &[String]) -> u32;
    let ways: [(&str, Way); 9] = [
        ("the first", |c, ids| number(c.remove(&ids[0]))),
        ("one between", |c, ids| number(c.remove(&ids[2]))),
        ("a context piece", |c, ids| number(c.remove(&ids[3]))),
        ("the last", |c, ids| number(c.remove(&ids[4]))),
        ("the newest", |c, _| number(c.remove_newest())),
        ("the text", |c, _| number(c.remove_role(Role::Text))),
        ("the context", |c, _| number(c.remove_role(Role::Context))),
        ("all", |c, _| number(c.remove_all())),
        ("everything", |c, _| {
            c.clear().expect("cleared").removal.expect("pieces went")
        }),
    ];
    for (name, way) in ways {
        let (setup, ids) = five();
        let before = (setup.collection.pieces(), setup.file.bytes());
        let removal = way(&setup.collection, &ids);
        assert!(setup.collection.pieces().len() < 5, "{name}");
        setup.back(removal);
        let after = (setup.collection.pieces(), setup.file.bytes());
        assert!(after == before, "{name}: {:?}", setup.texts());
        let twice = setup.collection.bring_back(removal, AT);
        assert!(!matches!(twice, Ok(BroughtBack::Pieces { .. })), "{name}");
        assert!(setup.collection.pieces() == before.0, "{name}: twice");
    }
}

#[test]
fn it_goes_to_its_old_place_and_what_is_new_stays() {
    let setup = empty();
    let ids: Vec<String> = ["a", "b", "c"]
        .iter()
        .zip(AT..)
        .map(|(text, at)| setup.add(text, Role::Context, at))
        .collect();
    // The last one, and another came after it.
    let last = number(setup.collection.remove(&ids[2]));
    setup.add("new", Role::Context, AT + 10);
    setup.back(last);
    assert_eq!(setup.texts(), ["a", "b", "c", "new"]);
    // All of them, and another came into the empty collection.
    let all = number(setup.collection.remove_all());
    setup.add("newer", Role::Context, AT + 11);
    setup.back(all);
    assert_eq!(setup.texts(), ["a", "b", "c", "new", "newer"]);
    // Its neighbour moved away meanwhile: it stands before the other one.
    let between = number(setup.collection.remove(&ids[1]));
    setup
        .collection
        .place(&ids[0], Role::Context, 9)
        .expect("moved");
    setup.back(between);
    assert_eq!(setup.texts(), ["b", "c", "new", "newer", "a"]);
    // Its neighbour went to the other collection.
    let between = number(setup.collection.remove(&ids[2]));
    setup
        .collection
        .move_to(&ids[1], Role::Text)
        .expect("moved");
    setup.back(between);
    assert_eq!(setup.texts(), ["c", "new", "newer", "a", "b"]);
}

/// Numbers that look random and are the same in every run.
struct Dice(u64);

impl Dice {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }
}

#[test]
fn removed_one_by_one_in_any_order_they_come_back_in_any_order() {
    let mut dice = Dice(0x5eed_0001);
    for round in 0..300 {
        let (setup, ids) = five();
        let before = setup.collection.pieces();
        let mut left = ids.clone();
        let mut removals = Vec::new();
        for _ in 0..1 + dice.below(5) {
            let id = left.remove(dice.below(left.len()));
            removals.push(number(setup.collection.remove(&id)));
        }
        while !removals.is_empty() {
            setup.back(removals.remove(dice.below(removals.len())));
        }
        assert!(
            setup.collection.pieces() == before,
            "{round}: {:?}",
            setup.texts()
        );
    }
}

/// Random removals, clearings, additions, times passing, failing writes and
/// "Undo", beside a list that only marks what is removed: the collection is
/// always that list without the marked ones, in its order. Half of the rounds also move and
/// enable pieces, where the order is the person's; nothing is lost there
/// either, and what wasn't removed keeps its order.
#[test]
fn random_sequences_lose_nothing_and_keep_the_order() {
    struct Known {
        id: String,
        role: Role,
        /// The removal that took it.
        gone: Option<u32>,
    }
    let mut dice = Dice(0x5eed_0002);
    let (mut undone, mut late, mut failed) = (0, 0, 0);
    for round in 0..400 {
        let setup = empty();
        let moves = round % 2 == 1;
        let mut known: Vec<Known> = Vec::new();
        let mut open: Vec<(u32, Instant)> = Vec::new();
        for step in 0..40 {
            let now = *setup.now.lock().unwrap();
            let there: Vec<String> = known
                .iter()
                .filter(|piece| piece.gone.is_none())
                .map(|piece| piece.id.clone())
                .collect();
            let before = setup.collection.pieces();
            let mut took = None;
            match dice.below(if moves { 12 } else { 10 }) {
                0..=2 => {
                    let role = [Role::Text, Role::Context][dice.below(2)];
                    let text = format!("{round}/{step}");
                    let id = setup.add(&text, role, AT + step);
                    known.push(Known {
                        id,
                        role,
                        gone: None,
                    });
                }
                3 | 4 if !there.is_empty() => {
                    let id = &there[dice.below(there.len())];
                    took = Some(setup.collection.remove(id));
                }
                5 => {
                    let role = [Role::Text, Role::Context][dice.below(2)];
                    took = Some(setup.collection.remove_role(role));
                }
                6 => took = Some(setup.collection.remove_all()),
                7 => setup.wait(Duration::from_millis(dice.below(6_000) as u64)),
                8 | 9 if !open.is_empty() => {
                    let (removal, until) = open[dice.below(open.len())];
                    let fails = dice.below(4) == 0;
                    setup.file.state().write_fails = fails;
                    let back = setup.collection.bring_back(removal, AT);
                    setup.file.state().write_fails = false;
                    if until <= now {
                        assert_eq!(back, Ok(BroughtBack::TooLate));
                        open.retain(|held| held.0 != removal);
                        late += 1;
                    } else if fails {
                        assert!(matches!(back, Err(CollectionError::NotWritten(_))));
                        assert!(setup.collection.pieces() == before);
                        failed += 1;
                    } else {
                        assert!(matches!(back, Ok(BroughtBack::Pieces { .. })));
                        open.retain(|held| held.0 != removal);
                        for piece in known.iter_mut().filter(|p| p.gone == Some(removal)) {
                            piece.gone = None;
                        }
                        // What was there keeps its order.
                        let old: HashSet<_> = before.iter().map(|p| p.id.clone()).collect();
                        let mut now = setup.collection.pieces();
                        now.retain(|piece| old.contains(&piece.id));
                        assert!(now == before, "{round}/{step}");
                        undone += 1;
                    }
                }
                10 | 11 if !there.is_empty() => {
                    let id = &there[dice.below(there.len())];
                    let role = [Role::Text, Role::Context][dice.below(2)];
                    let to = dice.below(6);
                    setup.collection.place(id, role, to).expect("moved");
                    if let Some(piece) = known.iter_mut().find(|piece| piece.id == *id) {
                        piece.role = role;
                    }
                }
                _ => {}
            }
            if let Some(Ok(Removed::Pieces {
                removed, removal, ..
            })) = took
            {
                for piece in known
                    .iter_mut()
                    .filter(|p| removed.iter().any(|r| r.id == p.id))
                {
                    piece.gone = Some(removal);
                }
                open.push((removal, now + UNDO_FOR));
            }
            let there = |role: Role| -> Vec<&str> {
                known
                    .iter()
                    .filter(|piece| piece.gone.is_none() && piece.role == role)
                    .map(|piece| piece.id.as_str())
                    .collect()
            };
            let pieces = setup.collection.pieces();
            for role in [Role::Text, Role::Context] {
                let mut is: Vec<&str> = pieces
                    .iter()
                    .filter(|piece| piece.role == role)
                    .map(|piece| piece.id.as_str())
                    .collect();
                let mut should = there(role);
                if moves {
                    is.sort_unstable();
                    should.sort_unstable();
                }
                assert_eq!(is, should, "{round}/{step} {role:?}");
            }
        }
    }
    assert!(
        undone > 300 && late > 20 && failed > 50,
        "{undone} {late} {failed}"
    );
}

#[test]
fn after_ten_seconds_it_is_gone_for_good() {
    let (setup, ids) = five();
    let first = number(setup.collection.remove(&ids[0]));
    setup.wait(Duration::from_secs(4));
    let second = number(setup.collection.remove_role(Role::Context));
    let offered = setup.collection.removed_lately();
    let seen: Vec<_> = offered
        .iter()
        .map(|held| (held.removal, held.pieces, held.text.as_str(), held.left_ms))
        .collect();
    assert_eq!(seen, [(first, 1, "t1", 6_000), (second, 2, "c1", 10_000)]);
    assert_eq!(offered[0].app_name.as_deref(), Some("Mail"));

    setup.wait(Duration::from_millis(6_000));
    assert_eq!(
        setup.collection.bring_back(first, AT),
        Ok(BroughtBack::TooLate)
    );
    assert_eq!(setup.collection.removed_lately().len(), 1);
    setup.wait(Duration::from_millis(3_999));
    setup.back(second);
    assert_eq!(setup.texts(), ["c1", "t2", "c2", "t3"]);
    assert_eq!(setup.collection.removed_lately(), []);
}

#[test]
fn an_undo_that_cannot_be_written_changes_nothing_and_can_be_tried_again() {
    let (setup, _) = five();
    let before = setup.collection.pieces();
    let all = number(setup.collection.remove_all());
    let new = setup.add("new", Role::Context, AT + 9);
    setup.file.state().write_fails = true;
    for _ in 0..2 {
        assert!(matches!(
            setup.collection.bring_back(all, AT),
            Err(CollectionError::NotWritten(_))
        ));
        assert_eq!(setup.texts(), ["new"]);
    }
    setup.file.state().write_fails = false;
    setup.back(all);
    let mut now = setup.collection.pieces();
    now.retain(|piece| piece.id != new);
    assert!(now == before);
    // And a removal that couldn't be written leaves nothing to bring back.
    setup.file.state().write_fails = true;
    assert!(setup.collection.remove_all().is_err());
    assert_eq!(setup.collection.removed_lately(), []);
}

#[test]
fn nothing_of_it_is_on_the_disk_meanwhile_and_a_new_start_has_none_of_it() {
    let (setup, ids) = five();
    setup.collection.remove(&ids[0]).expect("removed");
    let file = String::from_utf8(setup.file.bytes().expect("a file")).expect("text");
    assert!(!file.contains("t1") && file.contains("t3"));
    setup.collection.remove_all().expect("removed");
    assert_eq!(setup.file.bytes(), None);
    let (again, _) = setup.file.load();
    assert_eq!(again.pieces(), []);
    assert_eq!(again.removed_lately(), []);
    assert_eq!(again.bring_back(1, AT), Ok(BroughtBack::TooLate));
}

#[test]
fn no_dictation_takes_it_while_it_is_gone() {
    let (setup, _) = five();
    let all = number(setup.collection.remove_all());
    let taken = setup.collection.take_at_end_since(AT, true, true);
    assert_eq!(taken, crate::context_collection::TakenAtEnd::default());
    assert_eq!(setup.collection.context_pieces(), []);
    setup.back(all);
    let next = setup.collection.take_at_end_since(AT + 6_000, true, true);
    assert_eq!((next.text.pieces().len(), next.context.len()), (2, 2));
}

#[test]
fn a_recording_that_runs_when_it_comes_back_leaves_it_to_the_next_one() {
    let (setup, ids) = five();
    let began = AT + 1_000;
    // Disabled text, too, which an instruction alone would take.
    let text = number(setup.collection.remove_role(Role::Text));
    let context = number(setup.collection.remove(&ids[1]));
    setup.back(text);
    setup.back(context);
    let shown = setup.collection.free_tallies_since(began);
    assert_eq!((shown.text.pieces, shown.context.pieces), (0, 1));
    let taken = setup.collection.take_at_end_since(began, true, true);
    assert!(taken.text.is_empty() && taken.disabled.is_empty());
    assert_eq!(taken.context.len(), 1);
    assert_eq!(taken.context[0].text, "c2");
    // One that began after it takes them all.
    let next = AT + 5_001;
    let shown = setup.collection.free_tallies_since(next);
    assert_eq!((shown.text.pieces, shown.context.pieces), (2, 2));
    let taken = setup.collection.take_at_end_since(next, true, true);
    assert_eq!(
        (taken.text.pieces().len(), taken.disabled.pieces().len()),
        (2, 1)
    );
    assert_eq!(taken.context.len(), 2);
}

#[test]
fn text_a_dictation_had_taken_never_goes_in_twice() {
    // (its end, the rule, removed before its end, disabled once it is back)
    let cases = [
        (Outcome::Inserted, After::Disabled, true),
        (Outcome::Inserted, After::Removed, true),
        (Outcome::Inserted, After::Kept, false),
        (Outcome::Failed, After::Disabled, false),
    ];
    for (outcome, after, disabled) in cases {
        let setup = empty();
        setup.add("t", Role::Text, AT);
        let taken = setup.collection.take_at_end_since(AT + 1, true, true);
        assert_eq!(taken.text.pieces().len(), 1);
        let removal = number(setup.collection.remove_all());
        setup
            .collection
            .dictation_over_after(&taken.text, outcome, &after)
            .expect("nothing to write");
        setup.back(removal);
        let back = &setup.collection.pieces()[0];
        assert_eq!(back.disabled, disabled, "{outcome:?} {after:?}");
    }
    // It is still under way when the piece comes back: no other dictation
    // takes it, and its end disables it as if it had never been gone.
    let setup = empty();
    setup.add("t", Role::Text, AT);
    let taken = setup.collection.take_at_end_since(AT + 1, true, true);
    let removal = number(setup.collection.remove_all());
    setup.back(removal);
    let other = setup.collection.take_at_end_since(AT + 9_000, true, true);
    assert!(other.text.is_empty());
    setup
        .collection
        .dictation_over(&taken.text, Outcome::Inserted)
        .expect("written");
    assert!(setup.collection.pieces()[0].disabled);
}

#[test]
fn kept_text_that_newer_text_replaced_comes_back_disabled() {
    let setup = empty();
    setup.add("t", Role::Text, AT);
    let taken = setup.collection.take_at_end_since(AT + 1, true, true);
    let removal = number(setup.collection.remove_all());
    setup.add("newer", Role::Text, AT + 2);
    setup
        .collection
        .dictation_over_after(&taken.text, Outcome::Inserted, &After::Kept)
        .expect("written");
    setup.back(removal);
    let pieces = setup.collection.pieces();
    assert_eq!(setup.texts(), ["t", "newer"]);
    assert_eq!((pieces[0].disabled, pieces[1].disabled), (true, false));
}

#[test]
fn context_that_went_along_follows_its_rule_also_while_it_is_gone() {
    for (after, disabled) in [
        (After::Disabled, true),
        (After::Removed, true),
        (After::Kept, false),
    ] {
        let setup = empty();
        let id = setup.add("c", Role::Context, AT);
        let removal = number(setup.collection.remove(&id));
        setup
            .collection
            .context_over(&[id], &after)
            .expect("nothing to write");
        setup.back(removal);
        assert_eq!(setup.collection.pieces()[0].disabled, disabled, "{after:?}");
    }
}

#[test]
fn disabled_text_that_new_text_replaced_comes_back_disabled_beside_it() {
    let setup = empty();
    let ids = [
        setup.add("old", Role::Text, AT),
        setup.add("older", Role::Text, AT + 1),
    ];
    setup.collection.disable_after_use(&ids).expect("written");
    let before = setup.collection.pieces();
    setup.add("new", Role::Text, AT + 2);
    assert_eq!(setup.texts(), ["new"]);
    let offered = setup.collection.removed_lately();
    assert_eq!((offered.len(), offered[0].pieces), (1, 2));
    setup.back(offered[0].removal);
    assert_eq!(setup.texts(), ["old", "older", "new"]);
    assert!(setup.collection.pieces()[..2] == before);
    let taken = setup.collection.take_at_end_since(AT + 9_000, true, true);
    assert_eq!(
        (taken.text.pieces().len(), taken.disabled.pieces().len()),
        (1, 2)
    );
    // New text that replaces nothing offers nothing.
    let setup = empty();
    setup.add("one", Role::Text, AT);
    setup.add("two", Role::Text, AT + 1);
    assert_eq!(setup.collection.removed_lately(), []);
}

#[test]
fn no_debug_output_names_a_text() {
    let setup = empty();
    setup.add(MARKERS[0], Role::Text, AT);
    let removal = number(setup.collection.remove_all());
    let said = format!("{:?}", setup.collection.removed_lately());
    setup.file.state().write_fails = true;
    let error = setup.collection.bring_back(removal, AT);
    for marker in MARKERS {
        assert!(!said.contains(marker), "{said}");
        assert!(!format!("{error:?}").contains(marker));
    }
}

#[test]
fn a_thread_forgets_it_in_time_and_tells() {
    let file = FakeFile::default();
    let (mut collection, _) = file.load();
    collection.undo_for = Duration::from_millis(1_000);
    let collection = Arc::new(collection);
    let sink = Arc::new(RecordingSink::default());
    let forget = || forget_in_time(&collection, sink.clone());
    // Nothing to forget: no thread.
    forget();
    assert!(!collection.lock().lately.watched);

    let quiet = RecordingSink::default();
    for (text, wait) in [("one", 100), ("two", 0)] {
        listing::add(&collection, piece(text, "Mail", "Inbox"), AT, &quiet).expect("added");
        listing::remove_newest(&collection, &quiet).expect("removed");
        forget();
        std::thread::sleep(Duration::from_millis(wait));
    }
    assert_eq!(collection.removed_lately().len(), 2);
    let limit = Instant::now() + Duration::from_secs(10);
    while collection.lock().lately.watched && Instant::now() < limit {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!collection.lock().lately.watched, "the thread ended");
    assert_eq!(collection.lock().lately.removals.len(), 0);
    // Both at once where the thread woke late.
    let told = sink.take().len();
    assert!((1..=2).contains(&told), "told {told} times");
}

#[test]
fn text_a_dictation_put_in_stays_beside_a_piece_that_only_came_back() {
    // Two pieces, a recording, the second removed meanwhile and brought
    // back: it is no new text, so the first is disabled and not thrown away.
    for (after, disabled) in [(After::Disabled, true), (After::Kept, false)] {
        for back_before_the_end in [true, false] {
            let setup = empty();
            setup.add("one", Role::Text, AT);
            let two = setup.add("two", Role::Text, AT + 1);
            let removal = number(setup.collection.remove(&two));
            if back_before_the_end {
                setup.back(removal);
            }
            let taken = setup.collection.take_at_end_since(AT + 2, true, true);
            assert_eq!(taken.text.pieces().len(), 1);
            if !back_before_the_end {
                setup.back(removal);
            }
            setup
                .collection
                .dictation_over_after(&taken.text, Outcome::Inserted, &after)
                .expect("written");
            let case = format!("{after:?} {back_before_the_end}");
            assert_eq!(setup.texts(), ["one", "two"], "{case}");
            let pieces = setup.collection.pieces();
            assert_eq!(
                (pieces[0].disabled, pieces[1].disabled),
                (disabled, false),
                "{case}"
            );
        }
    }
}

/// A piece as the world beside the collection keeps it.
struct Ghost {
    id: String,
    role: Role,
    disabled: bool,
    /// The removal that holds it.
    gone: Option<u32>,
    /// Thrown away: its time was over, or a rule removed it.
    dead: bool,
    back_at: Option<i64>,
    /// The dictation that took it and isn't over.
    reserved: Option<usize>,
    /// How many results it went in with.
    went_in: usize,
}

/// Random dictations, two at once, among random removals and "Undo", beside
/// a plain list that says of each piece what has to be true of it, written
/// from the rules and not from the code.
#[test]
fn random_dictations_among_removals_and_undos_take_and_leave_what_they_should() {
    struct Running {
        number: usize,
        taken: crate::context_collection::TextPieces,
        ids: Vec<String>,
    }
    let mut dice = Dice(0x5eed_0003);
    let (mut undone, mut went, mut waited) = (0, 0, 0);
    for round in 0..600 {
        let setup = empty();
        let mut ghosts: Vec<Ghost> = Vec::new();
        let mut open: Vec<(u32, Instant)> = Vec::new();
        let mut began: Option<i64> = None;
        let mut running: Vec<Running> = Vec::new();
        // One rule a round, as an exit has one.
        let after = [After::Disabled, After::Removed, After::Kept][dice.below(3)].clone();
        for step in 0..60_i64 {
            let at = AT + 10 * step;
            let now = *setup.now.lock().unwrap();
            for (removal, _) in open.iter().filter(|(_, until)| *until <= now) {
                for ghost in ghosts.iter_mut().filter(|g| g.gone == Some(*removal)) {
                    ghost.dead = true;
                }
            }
            open.retain(|(_, until)| *until > now);
            let case = format!("{round}/{step} {after:?}");
            let mut took = None;
            match dice.below(13) {
                0..=2 => {
                    let role = [Role::Text, Role::Text, Role::Context][dice.below(3)];
                    let id = setup.add(&case, role, at);
                    if role == Role::Text {
                        let replaced = setup.collection.removed_lately();
                        let newest = replaced.last().map(|held| held.removal);
                        let mut any = false;
                        for ghost in ghosts.iter_mut().filter(|g| {
                            !g.dead && g.gone.is_none() && g.role == Role::Text && g.disabled
                        }) {
                            ghost.gone = newest;
                            any = true;
                        }
                        if any {
                            open.push((newest.expect("held"), now + UNDO_FOR));
                        }
                    }
                    ghosts.push(Ghost {
                        id,
                        role,
                        disabled: false,
                        gone: None,
                        dead: false,
                        back_at: None,
                        reserved: None,
                        went_in: 0,
                    });
                }
                3 | 4 => {
                    let there = setup.collection.pieces();
                    if !there.is_empty() {
                        took = Some(setup.collection.remove(&there[dice.below(there.len())].id));
                    }
                }
                5 => took = Some(setup.collection.remove_role(Role::Text)),
                6 => took = Some(setup.collection.remove_all()),
                7 => setup.wait(Duration::from_millis(dice.below(5_000) as u64)),
                8 | 9 if !open.is_empty() => {
                    let (removal, _) = open.swap_remove(dice.below(open.len()));
                    assert!(matches!(
                        setup.collection.bring_back(removal, at),
                        Ok(BroughtBack::Pieces { .. })
                    ));
                    for ghost in ghosts.iter_mut().filter(|g| g.gone == Some(removal)) {
                        ghost.gone = None;
                        ghost.back_at = Some(at);
                    }
                    undone += 1;
                }
                10 if began.is_none() => began = Some(at),
                11 if running.len() < 2 => {
                    if let Some(from) = began.take() {
                        let number = step as usize;
                        let taken = setup.collection.take_at_end_since(from, true, true);
                        let goes = |g: &Ghost| {
                            let late = g.back_at.is_some_and(|back| back > from);
                            !g.dead && g.gone.is_none() && !late
                        };
                        waited += ghosts
                            .iter()
                            .filter(|g| !g.dead && g.gone.is_none() && !goes(g))
                            .count();
                        let should: Vec<String> = ghosts
                            .iter()
                            .filter(|g| goes(g) && g.role == Role::Text)
                            .filter(|g| !g.disabled && g.reserved.is_none())
                            .map(|g| g.id.clone())
                            .collect();
                        let ids: Vec<String> =
                            taken.text.pieces().iter().map(|p| p.id.clone()).collect();
                        assert_eq!(ids, should, "{case}: text");
                        let context: Vec<&String> = ghosts
                            .iter()
                            .filter(|g| goes(g) && g.role == Role::Context)
                            .map(|g| &g.id)
                            .collect();
                        assert_eq!(
                            taken.context_ids.iter().collect::<Vec<_>>(),
                            context,
                            "{case}: context"
                        );
                        for ghost in ghosts.iter_mut().filter(|g| ids.contains(&g.id)) {
                            ghost.reserved = Some(number);
                        }
                        running.push(Running {
                            number,
                            taken: taken.text,
                            ids,
                        });
                    }
                }
                12 if !running.is_empty() => {
                    let over = running.swap_remove(dice.below(running.len()));
                    let inserted = dice.below(3) > 0;
                    let outcome = if inserted {
                        Outcome::Inserted
                    } else {
                        Outcome::Cancelled
                    };
                    setup
                        .collection
                        .dictation_over_after(&over.taken, outcome, &after)
                        .expect("written");
                    for ghost in ghosts.iter_mut() {
                        if ghost.reserved == Some(over.number) {
                            ghost.reserved = None;
                        }
                    }
                    if inserted {
                        went += over.ids.len();
                        let place = |id: &String| ghosts.iter().position(|g| g.id == *id);
                        // New text: collected after it, there, and never
                        // gone meanwhile.
                        let newest = ghosts
                            .iter()
                            .rposition(|g| {
                                !g.dead
                                    && g.gone.is_none()
                                    && g.role == Role::Text
                                    && !g.disabled
                                    && g.back_at.is_none()
                                    && !over.ids.contains(&g.id)
                            })
                            .unwrap_or(0);
                        let last = over
                            .ids
                            .iter()
                            .filter_map(place)
                            .filter(|at| {
                                let g = &ghosts[*at];
                                !g.dead && g.gone.is_none() && !g.disabled
                            })
                            .max();
                        let all_go = last.is_some_and(|last| newest > last);
                        let hit: Vec<usize> = over.ids.iter().filter_map(place).collect();
                        for at in hit {
                            let ghost = &mut ghosts[at];
                            ghost.went_in += 1;
                            if ghost.dead || ghost.disabled {
                                continue;
                            }
                            match (&after, ghost.gone.is_some()) {
                                (After::Kept, true) => ghost.disabled = newest > at,
                                (_, true) => ghost.disabled = true,
                                (After::Kept, false) => ghost.dead = all_go,
                                (After::Removed, false) => ghost.dead = true,
                                (_, false) if all_go => ghost.dead = true,
                                (_, false) => ghost.disabled = true,
                            }
                        }
                    }
                }
                _ => {}
            }
            if let Some(Ok(Removed::Pieces {
                removed, removal, ..
            })) = took
            {
                for ghost in ghosts
                    .iter_mut()
                    .filter(|g| removed.iter().any(|r| r.id == g.id))
                {
                    ghost.gone = Some(removal);
                }
                open.push((removal, now + UNDO_FOR));
            }
            let should: Vec<(&str, bool)> = ghosts
                .iter()
                .filter(|g| !g.dead && g.gone.is_none())
                .map(|g| (g.id.as_str(), g.disabled))
                .collect();
            let pieces = setup.collection.pieces();
            let is: Vec<(&str, bool)> =
                pieces.iter().map(|p| (p.id.as_str(), p.disabled)).collect();
            assert_eq!(is, should, "{case}");
            if after != After::Kept {
                assert!(ghosts.iter().all(|g| g.went_in <= 1), "{case}: twice");
            }
        }
    }
    assert!(
        undone > 1_000 && went > 300 && waited > 100,
        "{undone} {went} {waited}"
    );
}

/// "Undo" asked again, in the window after the tray or by a double click:
/// the pieces are there, so it must not say that they are gone.
#[test]
fn asked_again_it_says_that_they_are_back() {
    let (setup, _) = five();
    let all = number(setup.collection.remove_all());
    setup.back(all);
    for wait in [0, 60_000] {
        setup.wait(Duration::from_millis(wait));
        let again = setup.collection.bring_back(all, AT);
        assert_ne!(again, Ok(BroughtBack::TooLate), "after {wait} ms");
        assert_eq!(setup.texts().len(), 5);
    }
}
