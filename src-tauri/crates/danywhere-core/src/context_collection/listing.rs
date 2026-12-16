//! DanyWhere: the collected context as the settings show it, and the
//! changes the settings and the shortcuts (`context_keys`) make to it.
//!
//! The page asks for the list ([`listing`]): every context piece, the last
//! first, with its whole text, which goes to the window only then; text
//! pieces ([`Role::Text`]) and their numbers don't show here yet. Every change
//! made through this module ([`add`], [`remove_newest`], [`remove_piece`],
//! [`remove_all`]) tells the window through the port [`EventSink`] that the
//! collection changed ([`CoreEvent::CollectedContextChanged`]), with the
//! number of context pieces and characters only, and a call that changes nothing
//! tells nothing; the app's menu bar redraws its number on that event too.
//! Neither the event nor an error holds a text or a window title.

use serde::{Deserialize, Serialize};
use specta::Type;

use super::{
    chars_of, Added, CollectedPiece, CollectionError, ContextCollection, NewPiece, Removed, Role,
    Tally, Unreadable,
};
use crate::events::{CoreEvent, EventSink};

/// One piece as the settings list it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ListedPiece {
    pub id: String,
    /// The whole text, exactly as it was taken.
    pub text: String,
    pub app_name: Option<String>,
    pub window_title: Option<String>,
    /// When it was taken, in milliseconds since the Unix epoch.
    pub taken_at_ms: i64,
    /// The text's length in characters.
    pub chars: u32,
}

/// Without the text or the window's title.
impl std::fmt::Debug for ListedPiece {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ListedPiece")
            .field("id", &self.id)
            .field("app_name", &self.app_name)
            .field(
                "window_title_chars",
                &self.window_title.as_deref().map(chars_of),
            )
            .field("taken_at_ms", &self.taken_at_ms)
            .field("chars", &self.chars)
            .finish()
    }
}

/// How many pieces the collection holds, with how many characters: what
/// the event says, and the line above the list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ContextTally {
    pub pieces: u32,
    pub chars: u32,
}

impl From<Tally> for ContextTally {
    fn from(tally: Tally) -> Self {
        Self {
            pieces: saturating(tally.pieces),
            chars: saturating(tally.chars),
        }
    }
}

impl From<ContextTally> for Tally {
    fn from(tally: ContextTally) -> Self {
        Self {
            pieces: tally.pieces as usize,
            chars: tally.chars as usize,
        }
    }
}

/// The collection as the settings show it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct CollectedContext {
    /// The newest first.
    pub pieces: Vec<ListedPiece>,
    pub tally: ContextTally,
    /// Why the file couldn't be used, or that a file set aside by this run
    /// or an earlier one is still there.
    pub unreadable: Option<Unreadable>,
}

/// The collection as the settings show it; `None` (no collection in this
/// run) shows as a file that can't be opened.
pub fn listing(collection: Option<&ContextCollection>) -> CollectedContext {
    let Some(collection) = collection else {
        return CollectedContext {
            unreadable: Some(Unreadable::Blocked),
            ..CollectedContext::default()
        };
    };
    // The page shows the context alone until it shows both roles.
    let pieces: Vec<CollectedPiece> = collection
        .pieces()
        .into_iter()
        .filter(|piece| piece.role == Role::Context)
        .collect();
    CollectedContext {
        pieces: pieces.iter().rev().map(listed).collect(),
        tally: tally_of(&pieces),
        unreadable: collection.unreadable(),
    }
}

/// Adds a piece as [`ContextCollection::add`] does, and tells the window
/// when it was added.
pub fn add(
    collection: &ContextCollection,
    new: NewPiece,
    taken_at_ms: i64,
    events: &dyn EventSink,
) -> Result<Added, CollectionError> {
    let added = collection.add(new, taken_at_ms)?;
    if let Added::Piece { left, .. } = &added {
        tell(events, left.context);
    }
    Ok(added)
}

/// Adds a piece to `role`'s collection as [`ContextCollection::add_as`]
/// does, and tells the window when it was added.
pub fn add_as(
    collection: &ContextCollection,
    new: NewPiece,
    role: Role,
    taken_at_ms: i64,
    events: &dyn EventSink,
) -> Result<Added, CollectionError> {
    let added = collection.add_as(new, role, taken_at_ms)?;
    if let Added::Piece { left, .. } = &added {
        tell(events, left.context);
    }
    Ok(added)
}

/// Tells the collection how a dictation that reserved the text pieces
/// `taken` ended, as [`ContextCollection::dictation_over`] does, and the
/// window and the menu bar when pieces went. A file that couldn't be
/// written is logged, without a text: the pieces are gone from this run
/// all the same.
pub fn dictation_over(
    collection: &ContextCollection,
    taken: &super::TextPieces,
    outcome: super::Outcome,
    events: &dyn EventSink,
) {
    let before = collection.tallies().all();
    match collection.dictation_over(taken, outcome) {
        Ok(Removed::Pieces { removed, left }) => {
            log::info!(
                "Collected context: {} text pieces used up ({outcome:?})",
                removed.len()
            );
            tell(events, left.context);
        }
        Ok(Removed::Nothing { .. }) => {}
        Err(error) => {
            log::warn!("Collected context: used-up text pieces not written: {error}");
            if collection.tallies().all() != before {
                tell(events, collection.tallies().context);
            }
        }
    }
}

/// Uses up the text pieces with `ids` as [`ContextCollection::use_up`]
/// does, and tells the window and the menu bar when pieces went. A file
/// that couldn't be written is logged, without a text.
pub fn use_up(collection: &ContextCollection, ids: &[String], events: &dyn EventSink) {
    if ids.is_empty() {
        return;
    }
    let before = collection.tallies().all();
    match collection.use_up(ids) {
        Ok(Removed::Pieces { removed, left }) => {
            log::info!(
                "Collected context: {} text pieces used up by a text put in again",
                removed.len()
            );
            tell(events, left.context);
        }
        Ok(Removed::Nothing { .. }) => {}
        Err(error) => {
            log::warn!("Collected context: used-up text pieces not written: {error}");
            if collection.tallies().all() != before {
                tell(events, collection.tallies().context);
            }
        }
    }
}

/// Removes the newest piece as [`ContextCollection::remove_newest`] does,
/// and tells the window when it went.
pub fn remove_newest(
    collection: &ContextCollection,
    events: &dyn EventSink,
) -> Result<Removed, CollectionError> {
    let removed = collection.remove_newest()?;
    if let Removed::Pieces { left, .. } = &removed {
        tell(events, left.context);
    }
    Ok(removed)
}

/// Removes the piece with the id `id`, tells the window when it went, and
/// returns the collection as it is now.
pub fn remove_piece(
    collection: &ContextCollection,
    id: &str,
    events: &dyn EventSink,
) -> Result<CollectedContext, CollectionError> {
    if let Removed::Pieces { left, .. } = collection.remove(id)? {
        tell(events, left.context);
    }
    Ok(listing(Some(collection)))
}

/// Removes everything collected ([`ContextCollection::clear`]), tells the
/// window when anything went, and returns the collection as it is now.
pub fn remove_all(
    collection: &ContextCollection,
    events: &dyn EventSink,
) -> Result<CollectedContext, CollectionError> {
    let cleared = collection.clear()?;
    let shown = listing(Some(collection));
    if cleared.changed() {
        events.send(CoreEvent::CollectedContextChanged(shown.tally));
    }
    Ok(shown)
}

fn tell(events: &dyn EventSink, left: Tally) {
    events.send(CoreEvent::CollectedContextChanged(left.into()));
}

fn tally_of(pieces: &[CollectedPiece]) -> ContextTally {
    super::tally_of(pieces).into()
}

fn saturating(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

fn listed(piece: &CollectedPiece) -> ListedPiece {
    ListedPiece {
        id: piece.id.clone(),
        text: piece.text.clone(),
        app_name: piece.app_name.clone(),
        window_title: piece.window_title.clone(),
        taken_at_ms: piece.taken_at_ms,
        chars: saturating(chars_of(&piece.text)),
    }
}

#[cfg(test)]
mod tests;
