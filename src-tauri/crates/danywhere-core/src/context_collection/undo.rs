//! DanyWhere: pieces that were removed come back with "Undo" for
//! [`UNDO_FOR`], whoever removed them: the page, the tray or a shortcut,
//! one alone, a role's, all of them, or the disabled text new text
//! replaced.
//!
//! What was removed at once is one [`Removal`] with a number of its own. It
//! is gone from the collection and from the file as soon as it is removed,
//! so no dictation takes it and nothing of it is left on the disk; the
//! memory of this run alone still holds it, until its time is over
//! ([`forget_in_time`]) or the app ends.
//!
//! [`ContextCollection::bring_back`] puts the pieces back as they were, new
//! or disabled, to their old places ([`place_in`]) among what the
//! collection holds by then, which stays. Two things can have happened
//! meanwhile:
//!
//! - a dictation that had taken a piece before it was removed put it in: by
//!   any rule but "kept" the piece comes back disabled, or the next
//!   dictation would put it in a second time ([`used`]);
//! - a dictation records: a piece that comes back goes along from the next
//!   one on ([`Lately::waits_for_next`]). It is no text collected since, so
//!   what that dictation put in stays disabled beside it (`disabled::mark`).
//!
//! No `Debug` output or error here holds a text.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use specta::Type;

use super::{
    refuse_if_blocked, tallies_of, CollectedPiece, CollectionError, ContextCollection, Role, State,
    Tallies,
};
use crate::events::{CoreEvent, EventSink};
use crate::history_clear::UNDO_SECONDS;

/// How long removed pieces can be brought back.
pub const UNDO_FOR: Duration = Duration::from_secs(UNDO_SECONDS);

/// How many characters of a piece name it in the window's notice, which
/// shortens it further.
const NAMED_BY: usize = 200;

/// A piece's id and the role it was in.
type Placed = (String, Role);

/// What was removed at once.
struct Removal {
    number: u32,
    /// In their order.
    pieces: Vec<CollectedPiece>,
    /// Every piece there was before, with those that were removed earlier
    /// and could still come back, in their order.
    order: Vec<Placed>,
    until: Instant,
}

/// The removals of the last moments, and what came back.
#[derive(Default)]
pub(super) struct Lately {
    /// The newest comes last.
    removals: Vec<Removal>,
    /// The number of the last one.
    last: u32,
    /// When each piece that came back did, in milliseconds since the Unix
    /// epoch.
    back: HashMap<String, i64>,
    /// The removals of this run that came back, each with how many pieces.
    done: HashMap<u32, usize>,
    /// A thread waits for the next one's time to be over.
    watched: bool,
}

impl Lately {
    /// Whether the piece `id` came back after `began_ms`, when a recording
    /// began: that dictation doesn't take it.
    pub(super) fn waits_for_next(&self, id: &str, began_ms: i64) -> bool {
        self.back.get(id).is_some_and(|back| *back > began_ms)
    }

    /// Whether the piece `id` was gone and came back: it is no new text.
    pub(super) fn came_back(&self, id: &str) -> bool {
        self.back.contains_key(id)
    }

    /// Whether a removed piece still has the id `id`.
    pub(super) fn holds(&self, id: &str) -> bool {
        self.pieces().any(|piece| piece.id == id)
    }

    fn pieces(&self) -> impl Iterator<Item = &CollectedPiece> {
        self.removals.iter().flat_map(|removal| &removal.pieces)
    }

    fn pieces_mut(&mut self) -> impl Iterator<Item = &mut CollectedPiece> {
        self.removals
            .iter_mut()
            .flat_map(|removal| &mut removal.pieces)
    }

    fn forget_over(&mut self, now: Instant) -> bool {
        let before = self.removals.len();
        self.removals.retain(|removal| removal.until > now);
        self.removals.len() < before
    }
}

/// One removal that can still be taken back, as the window and the tray
/// name it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct RemovedPieces {
    /// What "Undo" names.
    pub removal: u32,
    pub pieces: u32,
    /// The beginning of the first one's text.
    pub text: String,
    pub app_name: Option<String>,
    /// How much of its time is left, in milliseconds.
    pub left_ms: u32,
}

/// Without the text.
impl std::fmt::Debug for RemovedPieces {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemovedPieces")
            .field("removal", &self.removal)
            .field("pieces", &self.pieces)
            .field("text_chars", &self.text.chars().count())
            .field("left_ms", &self.left_ms)
            .finish()
    }
}

/// What [`ContextCollection::bring_back`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BroughtBack {
    /// So many pieces are back, in the collection and on the disk.
    Pieces { pieces: usize, left: Tallies },
    /// These came back already, so many of them, by another "Undo" for the
    /// same removal (the window's after the tray's, a double click): nothing
    /// changed.
    Already { pieces: usize },
    /// Its time is over: nothing changed.
    TooLate,
}

impl ContextCollection {
    /// Brings back what the removal `removal` took, at `now_ms`
    /// (milliseconds since the Unix epoch). Where it can't be written, the
    /// collection is as it was, and it can be tried again until the
    /// removal's time is over.
    pub fn bring_back(&self, removal: u32, now_ms: i64) -> Result<BroughtBack, CollectionError> {
        let mut state = self.lock();
        state.lately.forget_over((self.clock)());
        let Some(at) = state
            .lately
            .removals
            .iter()
            .position(|held| held.number == removal)
        else {
            return Ok(match state.lately.done.get(&removal) {
                Some(&pieces) => BroughtBack::Already { pieces },
                None => BroughtBack::TooLate,
            });
        };
        refuse_if_blocked(&state)?;
        let before = state.pieces.clone();
        let State { pieces, lately, .. } = &mut *state;
        let held = &lately.removals[at];
        let old = OldOrder::of(&held.order);
        let returning = held.pieces.clone();
        let mut order = placed(pieces);
        for piece in &returning {
            let to = place_in(&order, &piece.id, piece.role, &old);
            order.insert(to, (piece.id.clone(), piece.role));
            pieces.insert(to, piece.clone());
        }
        if let Err(error) = self.store(&state) {
            state.pieces = before;
            return Err(error);
        }
        state.lately.removals.remove(at);
        let State { pieces, lately, .. } = &mut *state;
        lately.done.insert(removal, returning.len());
        lately
            .back
            .retain(|id, _| pieces.iter().any(|piece| piece.id == *id));
        lately
            .back
            .extend(returning.iter().map(|piece| (piece.id.clone(), now_ms)));
        Ok(BroughtBack::Pieces {
            pieces: returning.len(),
            left: tallies_of(&state.pieces),
        })
    }

    /// What can still be brought back, the newest removal last.
    pub fn removed_lately(&self) -> Vec<RemovedPieces> {
        let now = (self.clock)();
        self.lock()
            .lately
            .removals
            .iter()
            .filter(|removal| removal.until > now)
            .map(|removal| {
                let first = removal.pieces.first();
                RemovedPieces {
                    removal: removal.number,
                    pieces: u32::try_from(removal.pieces.len()).unwrap_or(u32::MAX),
                    text: first
                        .map(|piece| piece.text.trim_start().chars().take(NAMED_BY).collect())
                        .unwrap_or_default(),
                    app_name: first.and_then(|piece| piece.app_name.clone()),
                    left_ms: u32::try_from((removal.until - now).as_millis()).unwrap_or(u32::MAX),
                }
            })
            .collect()
    }

    /// Keeps `removed`, which just went from a collection of the order
    /// `order` ([`order_now`]), and returns the removal's number.
    pub(super) fn hold(
        &self,
        state: &mut State,
        removed: Vec<CollectedPiece>,
        order: Vec<Placed>,
    ) -> u32 {
        let now = (self.clock)();
        let lately = &mut state.lately;
        lately.forget_over(now);
        lately.last = lately.last.wrapping_add(1);
        lately.removals.push(Removal {
            number: lately.last,
            pieces: removed,
            order,
            until: now + self.undo_for,
        });
        lately.last
    }

    /// Forgets the removals whose time is over: whether there were any,
    /// and when the next one's is. Without a next one the watch ends.
    fn forget_over(&self) -> (bool, Option<Duration>) {
        let now = (self.clock)();
        let mut state = self.lock();
        let forgot = state.lately.forget_over(now);
        let next = state
            .lately
            .removals
            .iter()
            .map(|removal| removal.until - now)
            .min();
        state.lately.watched = next.is_some();
        (forgot, next)
    }
}

/// Has a thread forget what was removed from `collection` once its time is
/// over, and tell `events` then, so the tray and the window stop offering
/// it. Called after every change; one thread at a time waits.
pub fn forget_in_time(collection: &Arc<ContextCollection>, events: Arc<dyn EventSink>) {
    {
        let mut state = collection.lock();
        if state.lately.watched || state.lately.removals.is_empty() {
            return;
        }
        state.lately.watched = true;
    }
    let watched = Arc::clone(collection);
    let spawned = std::thread::Builder::new()
        .name("removed-pieces".to_string())
        .spawn(move || loop {
            let (forgot, next) = watched.forget_over();
            if forgot {
                events.send(CoreEvent::CollectedContextChanged(watched.tallies().into()));
            }
            match next {
                Some(wait) => std::thread::sleep(wait),
                None => break,
            }
        });
    if let Err(error) = spawned {
        // The next change tries again; none is brought back after its time
        // all the same.
        log::warn!("Collected context: no thread to forget what was removed: {error}");
        collection.lock().lately.watched = false;
    }
}

/// A dictation's result went in with pieces it had taken, those `took`
/// says. One that was removed meanwhile and may still come back is
/// disabled where it would be if it were there, and also where the rule
/// removes it: the person who brings it back wants its text, but no
/// dictation puts it in a second time by itself.
pub(super) fn used(state: &mut State, took: impl Fn(&CollectedPiece) -> bool) {
    for piece in state.lately.pieces_mut().filter(|piece| took(piece)) {
        piece.disabled = true;
    }
}

fn placed(pieces: &[CollectedPiece]) -> Vec<Placed> {
    pieces
        .iter()
        .map(|piece| (piece.id.clone(), piece.role))
        .collect()
}

/// The order of the collection with every piece that can still come back
/// in its place.
pub(super) fn order_now(state: &State) -> Vec<Placed> {
    let mut order = placed(&state.pieces);
    // A newer removal knows where the pieces of an older one belong.
    for removal in state.lately.removals.iter().rev() {
        let old = OldOrder::of(&removal.order);
        for piece in &removal.pieces {
            let to = place_in(&order, &piece.id, piece.role, &old);
            order.insert(to, (piece.id.clone(), piece.role));
        }
    }
    order
}

/// An order as a removal kept it: each piece's place and role by its id.
struct OldOrder<'a>(HashMap<&'a str, (usize, Role)>);

impl<'a> OldOrder<'a> {
    fn of(order: &'a [Placed]) -> Self {
        Self(
            order
                .iter()
                .enumerate()
                .map(|(at, (id, role))| (id.as_str(), (at, *role)))
                .collect(),
        )
    }
}

/// Where in `order` the piece `id` of `role` goes back to: where the fewest
/// pieces of its role are on another side of it than they were in `old`,
/// then the fewest of both roles, then the first such place. So it stands
/// among its old neighbours, also where some are gone or were moved; a
/// piece that is new since has no say.
fn place_in(order: &[Placed], id: &str, role: Role, old: &OldOrder<'_>) -> usize {
    let Some((own, _)) = old.0.get(id) else {
        return order.len();
    };
    // Which side of it a piece belongs to: +1 behind it, -1 before it.
    let side = |other: &Placed| -> (i64, i64) {
        match old.0.get(other.0.as_str()) {
            None => (0, 0),
            Some((at, was)) => {
                let side = if at < own { -1 } else { 1 };
                let same = other.1 == role && *was == role;
                (if same { side } else { 0 }, side)
            }
        }
    };
    // Passing a piece that belongs before it takes one wrong side away,
    // passing one that belongs behind it adds one.
    let mut wrong = (0, 0);
    let mut best = (wrong, 0);
    for (at, other) in order.iter().enumerate() {
        let (same, any) = side(other);
        wrong = (wrong.0 + same, wrong.1 + any);
        if wrong < best.0 {
            best = (wrong, at + 1);
        }
    }
    best.1
}

#[cfg(test)]
mod tests;
