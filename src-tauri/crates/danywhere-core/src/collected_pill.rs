//! DanyWhere: the collected context in a dictation's pill: a paperclip with
//! how many pieces there are and their length, plain while they go along
//! with the dictation's post-processing, crossed out while they stay behind
//! (its end doesn't send them, or it isn't post-processed). Nothing shows
//! without pieces.
//!
//! The collection never expires, so a piece forgotten hours ago would go to
//! a provider with the next dictation; the pill says so before it does.
//!
//! While the recording runs the number is live: every change of the
//! collection ([`CollectedPill::changed`]) shows at once. When it ends, the
//! number stays at what the dictation took ([`CollectedPill::decide`] with
//! the tally it took), and later changes of the collection belong to the
//! next dictation. Whether they go along follows the end the dictation is
//! expected to take, as the speech bubble does (`send_context`): at the
//! start, at the cut for a spoken instruction and at the end.
//!
//! The number belongs to one recording session: a late word of an earlier
//! dictation never changes the pill of a newer one.
//!
//! Numbers only: no text, application or window title reaches the overlay
//! or the log from here.

use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::context_collection::{CollectedPieces, Tally};
use crate::surface::Surface;

/// The collected context as a dictation's pill shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct DictationPieces {
    /// How many pieces; never 0 (no pieces: nothing shows).
    pub pieces: u32,
    /// Their length in characters, all together.
    pub chars: u32,
    /// They go along with the dictation's post-processing.
    pub goes: bool,
}

impl DictationPieces {
    /// What the pill shows for `tally`: nothing without pieces.
    pub fn of(tally: Tally, goes: bool) -> Option<Self> {
        (tally.pieces > 0).then(|| Self {
            pieces: saturating(tally.pieces),
            chars: saturating(tally.chars),
            goes,
        })
    }
}

fn saturating(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// The tally of `pieces` as a request carries them.
pub fn tally_of(pieces: &[crate::collected_context::ContextPiece]) -> Tally {
    Tally {
        pieces: pieces.len(),
        chars: pieces.iter().map(|piece| piece.text.chars().count()).sum(),
    }
}

#[derive(Default)]
struct State {
    /// The recording session the pill shows; `None` before the first.
    session: Option<u64>,
    /// Its recording runs: changes of the collection show.
    live: bool,
    goes: bool,
    tally: Tally,
}

/// The number in the pill of the dictation the overlay shows. The app's
/// dictation state owns one (`dictation_state::DictationState`).
#[derive(Default)]
pub struct CollectedPill(Mutex<State>);

impl CollectedPill {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The recording of `session` starts: its pill shows the pieces of
    /// `collection` now, going along while the end it is expected to take
    /// sends them (`goes`). A collection that can't be read shows none,
    /// and the dictation goes on.
    pub fn begin(
        &self,
        surface: &dyn Surface,
        session: u64,
        collection: &dyn CollectedPieces,
        goes: bool,
    ) {
        let tally = collection.tally().unwrap_or_else(|reason| {
            log::warn!("The collected context can't be counted for the pill: {reason}");
            Tally::default()
        });
        let mut state = self.lock();
        *state = State {
            session: Some(session),
            live: true,
            goes,
            tally,
        };
        show(surface, &state);
    }

    /// The collection changed to `tally`: the pill shows it while the
    /// recording runs, and not after its end.
    pub fn changed(&self, surface: &dyn Surface, tally: Tally) {
        let mut state = self.lock();
        if !state.live {
            return;
        }
        state.tally = tally;
        show(surface, &state);
    }

    /// The end of `session`'s dictation is decided anew: whether the pieces
    /// go along (`goes`), and, when its recording ended, what it took
    /// (`taken`), which the pill keeps from then on. `taken` is `None` at a
    /// cut for a spoken instruction, where the recording runs on. Nothing
    /// changes for another session than the one the pill shows.
    pub fn decide(&self, surface: &dyn Surface, session: u64, goes: bool, taken: Option<Tally>) {
        let mut state = self.lock();
        if state.session != Some(session) {
            return;
        }
        state.goes = goes;
        if let Some(taken) = taken {
            state.live = false;
            state.tally = taken;
        }
        show(surface, &state);
    }

    /// The dictation was cancelled: later changes of the collection don't
    /// show in its pill any more.
    pub fn cancel(&self) {
        self.lock().live = false;
    }
}

fn show(surface: &dyn Surface, state: &State) {
    surface.set_dictation_pieces(DictationPieces::of(state.tally, state.goes));
}

#[cfg(test)]
mod tests;
