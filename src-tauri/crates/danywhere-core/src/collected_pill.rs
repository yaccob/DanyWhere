//! DanyWhere: the collected pieces in a dictation's pill, one sign for each
//! of the two collections that has pieces ([`DictationPieces`]): the text's,
//! which the dictation puts in with what was spoken, and the context's (the
//! paperclip), each with how many pieces there are and their length. The
//! context's is plain while it goes along with the dictation's
//! post-processing, crossed out while it stays behind (its end doesn't send
//! it, or it isn't post-processed); the text goes in with the dictation
//! wherever the exit's text rule takes it along (`workflow::PieceRule`,
//! the factory's always), and is crossed out where it doesn't ([`Goes`]).
//! Nothing shows without pieces.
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

use crate::context_collection::{CollectedPieces, Tallies, Tally};
use crate::surface::Surface;

/// One collection's sign in a dictation's pill.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct PiecesSign {
    /// How many pieces; never 0 (no pieces: no sign).
    pub pieces: u32,
    /// Their length in characters, all together.
    pub chars: u32,
    /// They go along with the dictation: the text where the exit's text
    /// rule takes it along, the context while its end sends it to
    /// post-processing.
    pub goes: bool,
}

/// Whether each kind of pieces goes along with a dictation, for its pill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Goes {
    /// The text pieces (`workflow::PieceRule::along` of the text).
    pub text: bool,
    /// The context pieces: the exit sends them and the dictation
    /// post-processes.
    pub context: bool,
}

/// The context's answer alone, the text going along as the factory has it.
impl From<bool> for Goes {
    fn from(context: bool) -> Self {
        Self {
            text: true,
            context,
        }
    }
}

impl PiecesSign {
    fn of(tally: Tally, goes: bool) -> Option<Self> {
        (tally.pieces > 0).then(|| Self {
            pieces: saturating(tally.pieces),
            chars: saturating(tally.chars),
            goes,
        })
    }
}

/// The collected pieces as a dictation's pill shows them: a sign for each
/// collection that has pieces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct DictationPieces {
    /// The text pieces, put in with what was spoken; `None`: none.
    pub text: Option<PiecesSign>,
    /// The context pieces (the paperclip); `None`: none.
    pub context: Option<PiecesSign>,
}

impl DictationPieces {
    /// What the pill shows for `tallies`, each kind going along as `goes`
    /// says (a `bool`: the context's, the text going along): nothing
    /// without pieces in either collection.
    pub fn of(tallies: Tallies, goes: impl Into<Goes>) -> Option<Self> {
        let goes = goes.into();
        let shown = Self {
            text: PiecesSign::of(tallies.text, goes.text),
            context: PiecesSign::of(tallies.context, goes.context),
        };
        (shown.text.is_some() || shown.context.is_some()).then_some(shown)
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
    goes: Option<Goes>,
    tallies: Tallies,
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
        goes: impl Into<Goes>,
    ) {
        // The text pieces a running dictation took are that one's.
        let tallies = collection.free_tallies().unwrap_or_else(|reason| {
            log::warn!("The collected context can't be counted for the pill: {reason}");
            Tallies::default()
        });
        let mut state = self.lock();
        *state = State {
            session: Some(session),
            live: true,
            goes: Some(goes.into()),
            tallies,
        };
        show(surface, &state);
    }

    /// The collection changed to `tallies`: the pill shows it while the
    /// recording runs, and not after its end.
    pub fn changed(&self, surface: &dyn Surface, tallies: Tallies) {
        let mut state = self.lock();
        if !state.live {
            return;
        }
        state.tallies = tallies;
        show(surface, &state);
    }

    /// The end of `session`'s dictation is decided anew: whether the pieces
    /// go along (`goes`), and, when its recording ended, what it took
    /// (`taken`), which the pill keeps from then on. `taken` is `None` at a
    /// cut for a spoken instruction, where the recording runs on. Nothing
    /// changes for another session than the one the pill shows.
    pub fn decide(
        &self,
        surface: &dyn Surface,
        session: u64,
        goes: impl Into<Goes>,
        taken: Option<Tallies>,
    ) {
        let mut state = self.lock();
        if state.session != Some(session) {
            return;
        }
        state.goes = Some(goes.into());
        if let Some(taken) = taken {
            state.live = false;
            state.tallies = taken;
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
    surface.set_dictation_pieces(DictationPieces::of(
        state.tallies,
        state.goes.unwrap_or(Goes {
            text: true,
            context: false,
        }),
    ));
}

#[cfg(test)]
mod tests;
