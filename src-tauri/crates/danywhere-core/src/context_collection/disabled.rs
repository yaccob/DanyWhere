//! DanyWhere: disabled text (user, 2026-12-16: "Text soll liegen
//! bleiben", in the word "deaktiviert"). A text piece a result went in
//! with, into the field, onto the clipboard or kept in History, stays where
//! it is, disabled ([`CollectedPiece::disabled`]), instead of going:
//!
//! - a dictation doesn't take it by itself any more
//!   ([`ContextCollection::take_at_end`] reserves only new text), and the
//!   numbers the overlay, the menu bar and the page show count only what
//!   goes along with the next dictation;
//! - a spoken instruction alone, with nothing dictated and no new text,
//!   works on all of it again, in its order ([`TakenAtEnd::disabled`],
//!   `dictation_flow::text_pieces::with_disabled_for_instruction`), as often
//!   as the person likes; it stays disabled afterwards;
//! - collecting new text removes it ([`ContextCollection::add_as`]); a
//!   dictation under way keeps the copy it took, and the text it took goes
//!   once its result is in rather than stay disabled beside the new text;
//! - removing, clearing and moving treat it as any other piece; moved to
//!   the context, or back, it is new again;
//! - the page Pieces switches it on again ([`ContextCollection::enable`]),
//!   and the next dictation takes it as new text;
//! - it survives a restart: the file says so, a piece without the mark is
//!   new.
//!
//! After a cancel, an error or a post-processing without a result the
//! pieces stay new, as before.
//!
//! What becomes of the text a dictation took is the rule of the exit it
//! took (`workflow::Pieces`, `ExitValues::pieces`), which the dictation
//! hands in ([`ContextCollection::dictation_over_after`]): disabled, as
//! the factory has it and as above, removed, or kept new for the next
//! dictation ([`AfterUse::of`]). The same rule's context part may disable
//! or remove the context pieces that went along with a result
//! ([`ContextCollection::context_over`]); a disabled context piece goes
//! along with no dictation until the page Pieces switches it on again or
//! it is moved. [`AFTER_USE`] is the factory's text rule, for the text of
//! an entry from before that kept none.
//!
//! [`TakenAtEnd::disabled`]: super::TakenAtEnd::disabled

use super::{
    refuse_if_blocked, tallies_of, undo, CollectedPiece, CollectionError, ContextCollection,
    PieceSummary, Role, Tallies,
};

/// What follows for text pieces a result went in with, as a reading of
/// the exit's text rule ([`AfterUse::of`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AfterUse {
    /// They change at all: false where the rule keeps them new
    /// (`After::Kept`), unless new text was collected since, which removes
    /// them by every rule.
    pub changes: bool,
    /// Where they change: they stay, disabled (true), or go from the
    /// collection (false).
    pub stays_disabled: bool,
    /// A spoken instruction alone, with nothing dictated and no new text,
    /// works on the disabled text again: true by every rule, since the
    /// model has no value for it; it finds disabled text only where a rule
    /// left some.
    pub instruction_alone_takes_it: bool,
}

/// The factory's rule (user, 2026-12-16; `workflow::Pieces::factory`): the
/// text stays, disabled, and an instruction alone takes it again.
pub const AFTER_USE: AfterUse = AfterUse {
    changes: true,
    stays_disabled: true,
    instruction_alone_takes_it: true,
};

impl AfterUse {
    /// The reading of `after`, what the exit's rule says becomes of the
    /// text pieces afterwards. One this build doesn't know reads as the
    /// factory's (a workflow with one doesn't run: `workflow::checks`).
    pub fn of(after: &crate::workflow::After) -> Self {
        use crate::workflow::After;
        match after {
            After::Disabled | After::Unknown(_) => AFTER_USE,
            After::Removed => Self {
                stays_disabled: false,
                ..AFTER_USE
            },
            After::Kept => Self {
                changes: false,
                ..AFTER_USE
            },
        }
    }

    /// Whether a dictation whose spoken instruction was `heard`, with
    /// something said before the instruction's key or not (`said_before`:
    /// only where the model wrote a word of it, never in a pause,
    /// `HeardBefore::said`) and new text pieces or not (`new_text`),
    /// works on the disabled text.
    pub fn instruction_takes_disabled(
        self,
        heard: bool,
        said_before: bool,
        new_text: bool,
    ) -> bool {
        self.instruction_alone_takes_it && heard && !said_before && !new_text
    }
}

impl CollectedPiece {
    /// Whether it is disabled text.
    pub fn is_disabled_text(&self) -> bool {
        self.role == Role::Text && self.disabled
    }
}

/// What marking pieces as disabled changed: the pieces marked now, and how many
/// of each role go along with the next dictation since.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MarkedDisabled {
    Pieces {
        marked: Vec<PieceSummary>,
        left: Tallies,
    },
    Nothing {
        left: Tallies,
    },
}

impl ContextCollection {
    /// Tells the collection how a dictation that took `taken` ended: their
    /// reservation ends either way ([`ContextCollection::take_at_end`]);
    /// where a result with them went in ([`super::Outcome::disables`]), the
    /// pieces it took that are still new text pieces are disabled; one
    /// collected meanwhile, moved to the context or removed stays as it
    /// is. Otherwise nothing changes, and another dictation may take them.
    ///
    /// They are disabled from this run also where the file can't be
    /// written (a full disk, a file that couldn't be read): the next
    /// dictation would put them in a second time. The error says that the
    /// file still holds them as new, for the next start.
    pub fn dictation_over(
        &self,
        taken: &super::TextPieces,
        outcome: super::Outcome,
    ) -> Result<MarkedDisabled, CollectionError> {
        self.dictation_over_by(taken, outcome, AFTER_USE)
    }

    /// [`ContextCollection::dictation_over`] by the exit's text rule
    /// `after` ([`AfterUse::of`]): disabled, removed, or kept new.
    pub fn dictation_over_after(
        &self,
        taken: &super::TextPieces,
        outcome: super::Outcome,
        after: &crate::workflow::After,
    ) -> Result<MarkedDisabled, CollectionError> {
        self.dictation_over_by(taken, outcome, AfterUse::of(after))
    }

    /// The context pieces with the ids `ids` went along with a dictation
    /// whose post-processing gave a result that went in: the exit's
    /// context rule `after` disables them (`After::Disabled`), removes them
    /// (`After::Removed`) or leaves them as they are (`After::Kept`, the
    /// factory's). Only those still enabled context pieces; one moved to
    /// the text, removed or already disabled meanwhile stays as it is.
    pub fn context_over(
        &self,
        ids: &[String],
        after: &crate::workflow::After,
    ) -> Result<MarkedDisabled, CollectionError> {
        use crate::workflow::After;
        let mut state = self.lock();
        let hit = |piece: &CollectedPiece| {
            piece.role == Role::Context && !piece.disabled && ids.contains(&piece.id)
        };
        let marked: Vec<PieceSummary> = state
            .pieces
            .iter()
            .filter(|piece| hit(piece))
            .map(CollectedPiece::summary)
            .collect();
        let before = state.pieces.clone();
        if matches!(after, After::Disabled | After::Removed) {
            undo::used(&mut state, hit);
        }
        match after {
            After::Kept | After::Unknown(_) => {
                return Ok(MarkedDisabled::Nothing {
                    left: tallies_of(&state.pieces),
                })
            }
            After::Disabled => {
                for piece in state.pieces.iter_mut().filter(|piece| hit(piece)) {
                    piece.disabled = true;
                }
            }
            After::Removed => state.pieces.retain(|piece| !hit(piece)),
        }
        if marked.is_empty() {
            return Ok(MarkedDisabled::Nothing {
                left: tallies_of(&state.pieces),
            });
        }
        if let Err(error) = refuse_if_blocked(&state).and_then(|()| self.store(&state)) {
            // Disabled in this run all the same, as the text is; a
            // removal that can't be written leaves the pieces as they were.
            if matches!(after, After::Removed) {
                state.pieces = before;
            }
            return Err(error);
        }
        Ok(MarkedDisabled::Pieces {
            marked,
            left: tallies_of(&state.pieces),
        })
    }

    /// [`ContextCollection::dictation_over`] by `rule`.
    pub(crate) fn dictation_over_by(
        &self,
        taken: &super::TextPieces,
        outcome: super::Outcome,
        rule: AfterUse,
    ) -> Result<MarkedDisabled, CollectionError> {
        let mut state = self.lock();
        for piece in taken.pieces() {
            state.reserved.remove(&piece.id);
        }
        if !outcome.disables() {
            return Ok(MarkedDisabled::Nothing {
                left: tallies_of(&state.pieces),
            });
        }
        let ids: Vec<String> = taken
            .pieces()
            .iter()
            .map(|piece| piece.id.clone())
            .collect();
        mark(self, &mut state, &ids, rule)
    }

    /// Marks the text pieces with the ids `ids` as disabled once a text with
    /// them went in later: History's entry of a dictation that gave its
    /// pieces back (its insertion failed, it was cancelled after its entry
    /// was kept), put in with "Paste Last Transcript", copied or inserted
    /// by the service. Only those still new text pieces and not reserved by
    /// a dictation under way; as [`ContextCollection::dictation_over`],
    /// also where the file can't be written.
    pub fn disable_after_use(&self, ids: &[String]) -> Result<MarkedDisabled, CollectionError> {
        self.disable_after_use_by(ids, &crate::workflow::After::Disabled)
    }

    /// [`ContextCollection::disable_after_use`] by the text rule `after`
    /// of the exit the entry's dictation took, as History keeps it with
    /// the entry's pieces (`EntryTextPieces::after`): disabled, removed or
    /// kept new.
    pub fn disable_after_use_by(
        &self,
        ids: &[String],
        after: &crate::workflow::After,
    ) -> Result<MarkedDisabled, CollectionError> {
        let mut state = self.lock();
        let free: Vec<String> = ids
            .iter()
            .filter(|id| !state.reserved.contains(*id))
            .cloned()
            .collect();
        mark(self, &mut state, &free, AfterUse::of(after))
    }

    /// Switches the disabled piece with the id `id` on again, as the page
    /// Pieces does: the next dictation takes it, text as new text, context
    /// as context. Returns how many of each role go along since, or `None`
    /// where nothing changed (a piece that is on, no such piece).
    pub fn enable(&self, id: &str) -> Result<Option<Tallies>, CollectionError> {
        let mut state = self.lock();
        let Some(piece) = state
            .pieces
            .iter_mut()
            .find(|piece| piece.id == id && piece.disabled)
        else {
            return Ok(None);
        };
        piece.disabled = false;
        if let Err(error) = refuse_if_blocked(&state).and_then(|()| self.store(&state)) {
            if let Some(piece) = state.pieces.iter_mut().find(|piece| piece.id == id) {
                piece.disabled = true;
            }
            return Err(error);
        }
        Ok(Some(tallies_of(&state.pieces)))
    }
}

/// Disables the new text pieces with the ids `ids`, or removes them where
/// `rule` says they go or where new text was collected since, which
/// starts a new collection, and writes it; leaves them new where `rule`
/// keeps them so and no new text was collected since.
fn mark(
    collection: &ContextCollection,
    state: &mut super::State,
    ids: &[String],
    rule: AfterUse,
) -> Result<MarkedDisabled, CollectionError> {
    let hit = |piece: &CollectedPiece| {
        piece.role == Role::Text && !piece.disabled && ids.contains(&piece.id)
    };
    // New text collected since the pieces were taken started a new
    // collection: they go rather than stay disabled beside it. A piece
    // collected before them and switched on meanwhile is no new text, nor is
    // one that was removed and came back, which that dictation left out.
    let taken_last = state
        .pieces
        .iter()
        .filter(|piece| hit(piece))
        .map(|piece| piece.taken_at_ms)
        .max();
    let newest_other = state
        .pieces
        .iter()
        .filter(|piece| piece.role == Role::Text && !piece.disabled && !ids.contains(&piece.id))
        .filter(|piece| !state.lately.came_back(&piece.id))
        .map(|piece| piece.taken_at_ms)
        .max();
    let newer = taken_last.is_some_and(|last| newest_other.is_some_and(|newest| newest > last));
    undo::used(state, |piece| {
        hit(piece)
            && (rule.changes || newest_other.is_some_and(|newest| newest > piece.taken_at_ms))
    });
    if !rule.changes && !newer {
        return Ok(MarkedDisabled::Nothing {
            left: tallies_of(&state.pieces),
        });
    }
    let mut marked = Vec::new();
    if rule.stays_disabled && !newer {
        for piece in state.pieces.iter_mut().filter(|piece| hit(piece)) {
            piece.disabled = true;
            marked.push(piece.summary());
        }
    } else {
        marked = state
            .pieces
            .iter()
            .filter(|piece| hit(piece))
            .map(CollectedPiece::summary)
            .collect();
        state.pieces.retain(|piece| !hit(piece));
    }
    if marked.is_empty() {
        return Ok(MarkedDisabled::Nothing {
            left: tallies_of(&state.pieces),
        });
    }
    refuse_if_blocked(state)?;
    collection.store(state)?;
    Ok(MarkedDisabled::Pieces {
        marked,
        left: tallies_of(&state.pieces),
    })
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "disabled/rule_tests.rs"]
mod rule_tests;
