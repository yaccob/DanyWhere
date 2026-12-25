//! DanyWhere: the collected context as the settings show it, and the
//! changes the settings and the shortcuts (`context_keys`) make to it.
//!
//! The page asks for the list ([`listing`]): both collections, the text
//! ([`Role::Text`]) and the context, each in its order (the first goes
//! first), every piece with its whole text, which goes to the window only
//! then. Every change made through this module (adding, removing one, the
//! newest, one collection or all, bringing back what was removed, placing a
//! piece elsewhere in either
//! collection) tells the window through the port [`EventSink`] that the
//! collection changed ([`CoreEvent::CollectedContextChanged`]), with the
//! number of pieces and characters of each collection only, and a call that
//! changes nothing tells nothing; the app's menu bar and a recording's pill
//! redraw their numbers on that event too. Neither the event nor an error
//! holds a text or a window title.

use serde::{Deserialize, Serialize};
use specta::Type;

use super::{
    chars_of, Added, BroughtBack, Cleared, CollectedPiece, CollectionError, ContextCollection,
    MarkedDisabled, Moved, NewPiece, Removed, Role, Tallies, Tally, Unreadable,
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
    /// Which collection it is in.
    pub role: Role,
    /// A piece a result already went in with, disabled by the rule of the
    /// exit its dictation took: the next dictation doesn't take it, a
    /// spoken instruction alone works on disabled text again, and the page
    /// can switch it on ([`super::disabled`]).
    pub disabled: bool,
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
            .field("role", &self.role)
            .field("disabled", &self.disabled)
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

/// How many pieces each collection holds, with how many characters: what
/// the event says, the menu bar's number and the lines above the lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct CollectionTallies {
    pub text: ContextTally,
    pub context: ContextTally,
}

impl From<Tallies> for CollectionTallies {
    fn from(tallies: Tallies) -> Self {
        Self {
            text: tallies.text.into(),
            context: tallies.context.into(),
        }
    }
}

impl From<CollectionTallies> for Tallies {
    fn from(tallies: CollectionTallies) -> Self {
        Self {
            text: tallies.text.into(),
            context: tallies.context.into(),
        }
    }
}

/// The collection as the settings show it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct CollectedContext {
    /// The text pieces, in their order: the first goes in first.
    pub text: Vec<ListedPiece>,
    /// The context pieces, in their order.
    pub context: Vec<ListedPiece>,
    pub tallies: CollectionTallies,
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
    let pieces = collection.pieces();
    let of = |role: Role| {
        pieces
            .iter()
            .filter(|piece| piece.role == role)
            .map(listed)
            .collect()
    };
    CollectedContext {
        text: of(Role::Text),
        context: of(Role::Context),
        tallies: super::tallies_of(&pieces).into(),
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
        tell(events, *left);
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
        tell(events, *left);
    }
    Ok(added)
}

/// Tells the collection how a dictation that reserved the text pieces
/// `taken` ended, as [`ContextCollection::dictation_over`] does, and tells
/// the window and the menu bar when pieces were disabled or came free
/// again: the pill of a dictation that records meanwhile counts the free
/// ones ([`ContextCollection::free_tallies`]). A file that couldn't be
/// written is logged, without a text: the pieces are disabled in this run
/// all the same.
pub fn dictation_over(
    collection: &ContextCollection,
    taken: &super::TextPieces,
    outcome: super::Outcome,
    events: &dyn EventSink,
) {
    match collection.dictation_over(taken, outcome) {
        Ok(MarkedDisabled::Pieces { marked, left }) => {
            log::info!(
                "Collected context: {} text pieces are disabled now ({outcome:?})",
                marked.len()
            );
            tell(events, left);
        }
        Ok(MarkedDisabled::Nothing { left }) => {
            if !taken.is_empty() {
                tell(events, left);
            }
        }
        Err(error) => {
            log::warn!("Collected context: text pieces disabled not written: {error}");
            tell(events, collection.tallies());
        }
    }
}

/// What a dictation took of the collection and the rule of the exit it
/// took for them afterwards, handed back when it is over
/// ([`pieces_over`]).
pub struct PiecesUsed<'a> {
    /// The text pieces it reserved.
    pub text: &'a super::TextPieces,
    /// What becomes of them where a result with them went in
    /// (`workflow::PieceRule::after` of the text).
    pub text_after: &'a crate::workflow::After,
    /// The ids of the context pieces that went along with its
    /// post-processing; none where they didn't.
    pub context_ids: &'a [String],
    /// What becomes of them (`workflow::PieceRule::after` of the context).
    pub context_after: &'a crate::workflow::After,
    /// Its post-processing gave a result, which the context went into.
    pub context_used: bool,
}

/// Tells the collection how a dictation that took `used` ended
/// (`outcome`): its text pieces as [`dictation_over`] does, by the exit's
/// text rule, and, where a result of its post-processing went in, its
/// context pieces by the exit's context rule
/// ([`ContextCollection::context_over`]); tells the window and the menu
/// bar of what changed.
pub fn pieces_over(
    collection: &ContextCollection,
    used: &PiecesUsed<'_>,
    outcome: super::Outcome,
    events: &dyn EventSink,
) {
    if !used.text.is_empty() {
        match collection.dictation_over_after(used.text, outcome, used.text_after) {
            Ok(MarkedDisabled::Pieces { marked, left }) => {
                log::info!(
                    "Collected context: {} text pieces are {} now ({outcome:?})",
                    marked.len(),
                    used.text_after.name()
                );
                tell(events, left);
            }
            Ok(MarkedDisabled::Nothing { left }) => tell(events, left),
            Err(error) => {
                log::warn!("Collected context: text pieces used not written: {error}");
                tell(events, collection.tallies());
            }
        }
    }
    if used.context_ids.is_empty() || !used.context_used || !outcome.disables() {
        return;
    }
    match collection.context_over(used.context_ids, used.context_after) {
        Ok(MarkedDisabled::Pieces { marked, left }) => {
            log::info!(
                "Collected context: {} context pieces are {} now ({outcome:?})",
                marked.len(),
                used.context_after.name()
            );
            tell(events, left);
        }
        Ok(MarkedDisabled::Nothing { .. }) => {}
        Err(error) => {
            log::warn!("Collected context: context pieces used not written: {error}");
            tell(events, collection.tallies());
        }
    }
}

/// Disables the text pieces with `ids` as [`ContextCollection::disable_after_use`]
/// does, and tells the window and the menu bar when any were. A file
/// that couldn't be written is logged, without a text.
pub fn disable_after_use(collection: &ContextCollection, ids: &[String], events: &dyn EventSink) {
    disable_after_use_by(collection, ids, &crate::workflow::After::Disabled, events);
}

/// [`disable_after_use`] by the text rule `after` of the exit the entry's
/// dictation took (`EntryTextPieces::after`).
pub fn disable_after_use_by(
    collection: &ContextCollection,
    ids: &[String],
    after: &crate::workflow::After,
    events: &dyn EventSink,
) {
    if ids.is_empty() {
        return;
    }
    match collection.disable_after_use_by(ids, after) {
        Ok(MarkedDisabled::Pieces { marked, left }) => {
            log::info!(
                "Collected context: {} text pieces are {} now, put in again",
                marked.len(),
                after.name()
            );
            tell(events, left);
        }
        Ok(MarkedDisabled::Nothing { .. }) => {}
        Err(error) => {
            log::warn!("Collected context: text pieces disabled not written: {error}");
            tell(events, collection.tallies());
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
        tell(events, *left);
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
        tell(events, left);
    }
    Ok(listing(Some(collection)))
}

/// Switches the disabled piece `id` on again
/// ([`ContextCollection::enable`]), tells the window when it changed, and
/// returns the collection as it is now.
pub fn enable_piece(
    collection: &ContextCollection,
    id: &str,
    events: &dyn EventSink,
) -> Result<CollectedContext, CollectionError> {
    if let Some(left) = collection.enable(id)? {
        tell(events, left);
    }
    Ok(listing(Some(collection)))
}

/// Removes everything collected ([`ContextCollection::clear`]), tells the
/// window when anything went, and returns the collection as it is now.
pub fn remove_all(
    collection: &ContextCollection,
    events: &dyn EventSink,
) -> Result<CollectedContext, CollectionError> {
    clear(collection, events)?;
    Ok(listing(Some(collection)))
}

/// [`remove_all`] for the shortcut: says what went.
pub fn clear(
    collection: &ContextCollection,
    events: &dyn EventSink,
) -> Result<Cleared, CollectionError> {
    let cleared = collection.clear()?;
    if cleared.changed() {
        tell(events, collection.tallies());
    }
    Ok(cleared)
}

/// Brings back what the removal `removal` took
/// ([`ContextCollection::bring_back`]), at `now_ms`, and tells the window
/// when it came.
pub fn bring_back(
    collection: &ContextCollection,
    removal: u32,
    now_ms: i64,
    events: &dyn EventSink,
) -> Result<BroughtBack, CollectionError> {
    let back = collection.bring_back(removal, now_ms)?;
    if let BroughtBack::Pieces { left, .. } = &back {
        tell(events, *left);
    }
    Ok(back)
}

/// Removes every piece of `role` ([`ContextCollection::remove_role`]),
/// the other collection's stay, and tells the window when any went.
pub fn remove_role(
    collection: &ContextCollection,
    role: Role,
    events: &dyn EventSink,
) -> Result<Removed, CollectionError> {
    let removed = collection.remove_role(role)?;
    if let Removed::Pieces { left, .. } = &removed {
        tell(events, *left);
    }
    Ok(removed)
}

/// Removes every piece of `role` as [`remove_role`] does, for the page's
/// "Clear Text" and "Clear Context", and returns the collection as it is
/// now.
pub fn clear_role(
    collection: &ContextCollection,
    role: Role,
    events: &dyn EventSink,
) -> Result<CollectedContext, CollectionError> {
    remove_role(collection, role, events)?;
    Ok(listing(Some(collection)))
}

/// Moves the piece with the id `id` to `role`'s end
/// ([`ContextCollection::move_to`]), and tells the window when it moved.
pub fn move_to(
    collection: &ContextCollection,
    id: &str,
    role: Role,
    events: &dyn EventSink,
) -> Result<Moved, CollectionError> {
    told(collection.move_to(id, role)?, events)
}

/// Moves the piece with the id `id` one place up within its collection
/// ([`ContextCollection::move_up`]), and tells the window when it moved.
pub fn move_up(
    collection: &ContextCollection,
    id: &str,
    events: &dyn EventSink,
) -> Result<Moved, CollectionError> {
    told(collection.move_up(id)?, events)
}

/// Moves the piece with the id `id` one place down within its collection
/// ([`ContextCollection::move_down`]), and tells the window when it moved.
pub fn move_down(
    collection: &ContextCollection,
    id: &str,
    events: &dyn EventSink,
) -> Result<Moved, CollectionError> {
    told(collection.move_down(id)?, events)
}

/// Puts the piece with the id `id` into `role` at `index`
/// ([`ContextCollection::place`]), tells the window when it moved, and
/// returns the collection as it is now.
pub fn place_piece(
    collection: &ContextCollection,
    id: &str,
    role: Role,
    index: usize,
    events: &dyn EventSink,
) -> Result<CollectedContext, CollectionError> {
    told(collection.place(id, role, index)?, events)?;
    Ok(listing(Some(collection)))
}

fn told(moved: Moved, events: &dyn EventSink) -> Result<Moved, CollectionError> {
    if let Moved::Piece { left, .. } = &moved {
        tell(events, *left);
    }
    Ok(moved)
}

fn tell(events: &dyn EventSink, left: Tallies) {
    events.send(CoreEvent::CollectedContextChanged(left.into()));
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
        role: piece.role,
        disabled: piece.disabled,
    }
}

#[cfg(test)]
mod tests;
