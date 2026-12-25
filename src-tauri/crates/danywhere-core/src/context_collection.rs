//! DanyWhere: the collection of collected context, the pieces of text a
//! person gathers for later dictations, and how it is kept in its file.
//!
//! A piece ([`CollectedPiece`]) holds an id of its own, its text exactly as
//! it was taken, the application's name and identifier and the window's
//! title where they are known, the time it was taken, and its [`Role`]:
//! text, which a dictation puts in together with what was spoken
//! ([`text`]), or context, which the language model reads besides. Adding
//! appends (a text of white space only isn't added); removing takes the
//! newest piece, one by its id, one role's or all; [`roles`] moves a piece
//! between and within the roles. Context never expires: it stays, across
//! restarts, until the person removes it; text pieces stay too once a result
//! with them is in, as disabled text, which no dictation takes by
//! itself any more ([`disabled`], [`ContextCollection::dictation_over`]). A request takes
//! the context with [`ContextCollection::context_pieces`], in order, as the
//! [`ContextPiece`]s that go out.
//!
//! What a removal took can be brought back for ten seconds ([`undo`]), out
//! of the memory of this run alone.
//!
//! The collection holds no file and no process: the time of a piece is
//! handed in, and the file is the port [`CollectionFile`] (the adapter is
//! `danywhere-storage`'s `context_file`). A change returns only once the
//! port wrote it; when that fails, the collection stays as it was, in
//! memory too. With the last piece removed the file is removed. Changes run
//! one after the other, from any thread.
//!
//! The file is a JSON object: `version`, `pieces` (a list of pieces) and
//! whatever a newer version adds, which stays, in the file and in each
//! piece. A piece's `role` is written for a text piece only: a piece
//! without one is context, so a file of the build before reads as it was,
//! and that build reads a text piece's role as a field it keeps. A file of which some pieces can't be read keeps the others in
//! their order ([`Opened::Partly`]); one of which nothing can be read is
//! set aside ([`Opened::SetAside`]); one that can't be read at all, or set
//! aside, blocks every change ([`Opened::Blocked`]) and stays untouched. A
//! file set aside stays until "Remove All", and every start finds it again
//! ([`ContextCollection::unreadable`]).
//!
//! The texts are often other people's: no `Debug` output, error or reason
//! of this module holds a text or a window title, only their lengths.
//!
//! The settings list the pieces and remove them through [`listing`],
//! which tells the window of each change; their "Remove All" is
//! [`ContextCollection::clear`], which also removes the files set aside
//! and a file that couldn't be opened, so that no text stays behind.
//!
//! A dictation takes its pieces through the port [`CollectedPieces`] when
//! its recording ends (`dictation_snapshot::build`); a collection that
//! can't be read then leaves that dictation without pieces.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::collected_context::ContextPiece;

/// The version of the file this build writes into a new file. A file of
/// another version keeps its number.
pub const FILE_VERSION: u64 = 1;

/// The file's key of the list of pieces.
const PIECES_KEY: &str = "pieces";
/// The file's key of its version.
const VERSION_KEY: &str = "version";

/// One piece of the collection, as it is kept.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectedPiece {
    /// Its own id, unique in the collection.
    pub id: String,
    /// The text exactly as it was taken.
    pub text: String,
    /// The name of the application it was taken from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_name: Option<String>,
    /// The application's identifier (a bundle id, a program's name).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
    /// The title of the window it was taken from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_title: Option<String>,
    /// When it was taken, in milliseconds since the Unix epoch.
    pub taken_at_ms: i64,
    /// Whether it is text to put in or context for the model. A piece
    /// stored without one is context, as every piece was before there
    /// were two; a context piece is stored without it, so a file without
    /// text pieces is what it was.
    #[serde(default, skip_serializing_if = "Role::is_context")]
    pub role: Role,
    /// A piece a result already went in with, where the rule of the exit
    /// the dictation took says so (`workflow::After::Disabled`; out of the
    /// box for text, never for context): it stays until the person
    /// removes it, switches it on again or (text only) collects new text,
    /// but no dictation takes it by itself any more, only a spoken
    /// instruction alone works on disabled text again ([`disabled`]).
    /// Stored only where it is so, so a file without such pieces is what
    /// it was, and a build before reads it as a new piece.
    #[serde(default, skip_serializing_if = "is_false")]
    pub disabled: bool,
    /// Fields a newer version wrote, kept as they are.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

/// The two collections a piece can be in.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// What is worked on and put in, together with what was spoken
    /// ([`text::dictation_text`]); disabled once a result with it is in
    /// ([`ContextCollection::dictation_over`], [`disabled`]).
    Text,
    /// What the language model should know besides; it stays until the
    /// person removes it.
    #[default]
    Context,
}

impl Role {
    /// The other role.
    pub fn other(self) -> Self {
        match self {
            Self::Text => Self::Context,
            Self::Context => Self::Text,
        }
    }

    fn is_context(&self) -> bool {
        *self == Self::Context
    }
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl CollectedPiece {
    /// What the caller tells the person about this piece.
    pub fn summary(&self) -> PieceSummary {
        PieceSummary {
            id: self.id.clone(),
            app_name: self.app_name.clone(),
            chars: chars_of(&self.text),
            role: self.role,
        }
    }
}

/// Without the text, the window's title or the unknown fields' values.
impl std::fmt::Debug for CollectedPiece {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CollectedPiece")
            .field("id", &self.id)
            .field("text_chars", &chars_of(&self.text))
            .field("app_name", &self.app_name)
            .field("app_id", &self.app_id)
            .field(
                "window_title_chars",
                &self.window_title.as_deref().map(chars_of),
            )
            .field("taken_at_ms", &self.taken_at_ms)
            .field("role", &self.role)
            .field("disabled", &self.disabled)
            .field("other_fields", &self.other.len())
            .finish()
    }
}

/// A piece to add: what was taken and where from.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct NewPiece {
    pub text: String,
    pub app_name: Option<String>,
    pub app_id: Option<String>,
    pub window_title: Option<String>,
}

/// Without the text or the window's title.
impl std::fmt::Debug for NewPiece {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NewPiece")
            .field("text_chars", &chars_of(&self.text))
            .field("app_name", &self.app_name)
            .field("app_id", &self.app_id)
            .field(
                "window_title_chars",
                &self.window_title.as_deref().map(chars_of),
            )
            .finish()
    }
}

/// How many pieces the collection holds, with how many characters in all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub pieces: usize,
    /// Characters (Unicode scalar values), not bytes.
    pub chars: usize,
}

/// How many pieces each role holds, with how many characters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tallies {
    pub text: Tally,
    pub context: Tally,
}

impl Tallies {
    /// Both roles together.
    pub fn all(&self) -> Tally {
        Tally {
            pieces: self.text.pieces + self.context.pieces,
            chars: self.text.chars + self.context.chars,
        }
    }

    /// The tally of `role`.
    pub fn of(&self, role: Role) -> Tally {
        match role {
            Role::Text => self.text,
            Role::Context => self.context,
        }
    }
}

/// A piece as the person hears of it: its application, its length and
/// which of the two collections it is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PieceSummary {
    pub id: String,
    pub app_name: Option<String>,
    pub chars: usize,
    pub role: Role,
}

/// What [`ContextCollection::add`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Added {
    /// The piece is in the collection and on the disk.
    Piece { piece: PieceSummary, left: Tallies },
    /// The text was white space only: nothing changed.
    Blank { left: Tallies },
}

/// What a removal did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Removed {
    /// These pieces are gone, in the collection and on the disk.
    Pieces {
        removed: Vec<PieceSummary>,
        left: Tallies,
        /// What brings them back ([`ContextCollection::bring_back`]).
        removal: u32,
    },
    /// There was nothing to remove (no piece, or none with that id):
    /// nothing changed.
    Nothing { left: Tallies },
}

/// Why a change wasn't made. Its reasons come from the port and from this
/// module and never hold a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CollectionError {
    /// Writing the file failed; the collection is as it was.
    NotWritten(String),
    /// The file couldn't be read or set aside at the start, so nothing is
    /// written in this run ([`Opened::Blocked`]).
    Blocked(String),
}

/// The settings window shows this text after its notice's title, so it
/// names the collection as the window does: "pieces".
impl std::fmt::Display for CollectionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotWritten(reason) => {
                write!(f, "the pieces can't be written: {reason}")
            }
            Self::Blocked(reason) => {
                write!(f, "the pieces aren't written in this run: {reason}")
            }
        }
    }
}

impl std::error::Error for CollectionError {}

/// What loading the file found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opened {
    /// No file: nothing collected.
    Fresh,
    /// Every piece of the file was read.
    Read { pieces: usize },
    /// Some pieces couldn't be read and are left out; the others stay in
    /// their order. The file keeps them until the next change.
    Partly { kept: usize, dropped: usize },
    /// Nothing could be read (`reason`); the file lies at `place` now and
    /// the collection starts empty.
    SetAside { place: String, reason: String },
    /// The file couldn't be read, or nothing could be read and it couldn't
    /// be set aside (`reason`): it stays as it is, the collection is empty
    /// and every change fails in this run.
    Blocked { reason: String },
}

/// The collection's file. Every method returns once it is done on the
/// disk; an error is a reason without the file's contents.
pub trait CollectionFile: Send + Sync {
    /// The file's bytes; `None` when there is no file.
    fn read(&self) -> Result<Option<Vec<u8>>, String>;
    /// Replaces the file with `bytes`, atomically, for the user only.
    fn write(&self, bytes: &[u8]) -> Result<(), String>;
    /// Removes the file; a file that isn't there counts as removed.
    fn remove(&self) -> Result<(), String>;
    /// Moves the file to a name of its own beside it and says where.
    fn set_aside(&self) -> Result<String, String>;
    /// Removes every file set aside beside it, of this run and of earlier
    /// ones, and says how many went; none counts as done.
    fn remove_set_aside(&self) -> Result<usize, String>;
    /// How many files set aside lie beside it, of this run and of earlier
    /// ones: what [`Self::remove_set_aside`] would remove.
    fn count_set_aside(&self) -> Result<usize, String>;
}

/// Why the collection's file couldn't be used, for the settings to say: a
/// file was set aside, at this start ([`Opened::SetAside`]) or an earlier
/// one, and is still there, or it blocks every change ([`Opened::Blocked`]).
/// [`ContextCollection::clear`] ends either.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Unreadable {
    SetAside,
    Blocked,
}

/// What [`ContextCollection::clear`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cleared {
    /// The pieces that went, oldest first.
    pub pieces: Vec<PieceSummary>,
    /// The other files that went: those set aside, and a file that
    /// couldn't be opened. They don't come back.
    pub files: usize,
    /// What brings the pieces back ([`ContextCollection::bring_back`]);
    /// `None`: none went.
    pub removal: Option<u32>,
}

impl Cleared {
    /// Whether anything changed.
    pub fn changed(&self) -> bool {
        !self.pieces.is_empty() || self.files > 0
    }
}

struct State {
    pieces: Vec<CollectedPiece>,
    /// The file's fields other than the pieces, its version among them.
    other: Map<String, Value>,
    /// Why nothing is written in this run.
    blocked: Option<String>,
    /// A file was set aside, at the start of this run or by an earlier
    /// one, and is still there.
    set_aside: bool,
    /// The ids of the text pieces a running dictation took
    /// ([`ContextCollection::take_at_end`]), which no other dictation takes
    /// until that one is over ([`ContextCollection::dictation_over`]). Only
    /// in memory: after a quit the file holds them as free pieces.
    reserved: std::collections::HashSet<String>,
    /// What was removed a moment ago and can still come back.
    lately: undo::Lately,
}

/// The collection of one app, with its file.
pub struct ContextCollection {
    file: Box<dyn CollectionFile>,
    state: Mutex<State>,
    /// The clock that says when a removal can't be taken back any more.
    clock: Box<dyn Fn() -> Instant + Send + Sync>,
    /// How long it can.
    undo_for: Duration,
}

impl ContextCollection {
    /// Loads the collection from `file`.
    pub fn load(file: Box<dyn CollectionFile>) -> (Self, Opened) {
        let mut state = State {
            pieces: Vec::new(),
            other: new_file_fields(),
            blocked: None,
            set_aside: false,
            reserved: std::collections::HashSet::new(),
            lately: undo::Lately::default(),
        };
        let opened = match file.read() {
            Err(reason) => {
                state.blocked = Some(reason.clone());
                Opened::Blocked { reason }
            }
            Ok(None) => Opened::Fresh,
            Ok(Some(bytes)) => match parse(&bytes) {
                Ok(parsed) => {
                    state.pieces = parsed.pieces;
                    state.other = parsed.other;
                    if parsed.dropped == 0 {
                        Opened::Read {
                            pieces: state.pieces.len(),
                        }
                    } else {
                        Opened::Partly {
                            kept: state.pieces.len(),
                            dropped: parsed.dropped,
                        }
                    }
                }
                Err(reason) => match file.set_aside() {
                    Ok(place) => {
                        state.set_aside = true;
                        Opened::SetAside { place, reason }
                    }
                    Err(error) => {
                        let reason = format!("{reason}, and it can't be set aside: {error}");
                        state.blocked = Some(reason.clone());
                        Opened::Blocked { reason }
                    }
                },
            },
        };
        // A file an earlier run set aside is still there: the settings
        // say so until it is removed. One that can't be counted says
        // nothing, as before there were any.
        if !state.set_aside && file.count_set_aside().is_ok_and(|count| count > 0) {
            state.set_aside = true;
        }
        (
            Self {
                file,
                state: Mutex::new(state),
                clock: Box::new(Instant::now),
                undo_for: undo::UNDO_FOR,
            },
            opened,
        )
    }

    /// Appends `new` to the context, taken at `taken_at_ms` (milliseconds
    /// since the Unix epoch), unless its text is white space only.
    pub fn add(&self, new: NewPiece, taken_at_ms: i64) -> Result<Added, CollectionError> {
        self.add_as(new, Role::Context, taken_at_ms)
    }

    /// Appends `new` to `role`'s collection, taken at `taken_at_ms`, unless
    /// its text is white space only.
    pub fn add_as(
        &self,
        new: NewPiece,
        role: Role,
        taken_at_ms: i64,
    ) -> Result<Added, CollectionError> {
        let mut state = self.lock();
        if new.text.trim().is_empty() {
            return Ok(Added::Blank {
                left: tallies_of(&state.pieces),
            });
        }
        refuse_if_blocked(&state)?;
        let piece = CollectedPiece {
            id: fresh_id(&state.pieces, &state.lately),
            text: new.text,
            app_name: new.app_name,
            app_id: new.app_id,
            window_title: new.window_title,
            taken_at_ms,
            role,
            disabled: false,
            other: Map::new(),
        };
        let summary = piece.summary();
        // New text starts a new collection: the disabled text goes
        // (`disabled`); a dictation under way keeps what it took.
        let before = (role == Role::Text).then(|| state.pieces.clone());
        let order = undo::order_now(&state);
        let mut replaced = Vec::new();
        if before.is_some() {
            (replaced, state.pieces) = std::mem::take(&mut state.pieces)
                .into_iter()
                .partition(CollectedPiece::is_disabled_text);
        }
        state.pieces.push(piece);
        if let Err(error) = self.store(&state) {
            match before {
                Some(before) => state.pieces = before,
                None => {
                    state.pieces.pop();
                }
            }
            return Err(error);
        }
        if !replaced.is_empty() {
            self.hold(&mut state, replaced, order);
        }
        Ok(Added::Piece {
            piece: summary,
            left: tallies_of(&state.pieces),
        })
    }

    /// Removes the newest piece of both roles: the one taken last,
    /// wherever it was moved (of two taken in the same millisecond, the
    /// later in the list).
    pub fn remove_newest(&self) -> Result<Removed, CollectionError> {
        let mut state = self.lock();
        let newest = state
            .pieces
            .iter()
            .enumerate()
            .max_by_key(|(index, piece)| (piece.taken_at_ms, *index))
            .map(|(index, _)| index);
        match newest {
            Some(index) => self.remove_at(&mut state, index),
            None => Ok(nothing(&state)),
        }
    }

    /// Removes the piece with the id `id`.
    pub fn remove(&self, id: &str) -> Result<Removed, CollectionError> {
        let mut state = self.lock();
        match state.pieces.iter().position(|piece| piece.id == id) {
            Some(index) => self.remove_at(&mut state, index),
            None => Ok(nothing(&state)),
        }
    }

    /// Removes every piece, and with them the file.
    pub fn remove_all(&self) -> Result<Removed, CollectionError> {
        let mut state = self.lock();
        if state.pieces.is_empty() {
            return Ok(nothing(&state));
        }
        refuse_if_blocked(&state)?;
        let (removed, removal) = self.take_all(&mut state)?;
        Ok(Removed::Pieces {
            removed,
            left: Tallies::default(),
            removal,
        })
    }

    /// Removes everything the person collected: every piece with the
    /// file, every file set aside beside it (of this run or an earlier
    /// one), and a file that couldn't be opened ([`Opened::Blocked`]),
    /// which ends the block. What the settings' "Remove All" does;
    /// [`Self::remove_all`] removes the pieces only.
    ///
    /// The files go first, the pieces last: when a file can't go, the
    /// pieces are as they were.
    pub fn clear(&self) -> Result<Cleared, CollectionError> {
        let mut state = self.lock();
        let mut files = 0;
        if state.blocked.is_some() {
            self.file.remove().map_err(CollectionError::NotWritten)?;
            state.blocked = None;
            state.other = new_file_fields();
            files += 1;
        }
        files += self
            .file
            .remove_set_aside()
            .map_err(CollectionError::NotWritten)?;
        state.set_aside = false;
        if state.pieces.is_empty() {
            return Ok(Cleared {
                files,
                ..Cleared::default()
            });
        }
        let (pieces, removal) = self.take_all(&mut state)?;
        Ok(Cleared {
            pieces,
            files,
            removal: Some(removal),
        })
    }

    /// Removes every piece there is, and says which and what brings them
    /// back.
    fn take_all(&self, state: &mut State) -> Result<(Vec<PieceSummary>, u32), CollectionError> {
        let order = undo::order_now(state);
        let removed = std::mem::take(&mut state.pieces);
        if let Err(error) = self.store(state) {
            state.pieces = removed;
            return Err(error);
        }
        let summaries = removed.iter().map(CollectedPiece::summary).collect();
        Ok((summaries, self.hold(state, removed, order)))
    }

    /// Why the file couldn't be used: it blocks every change, or a file was
    /// set aside, in this run or an earlier one; until [`Self::clear`].
    pub fn unreadable(&self) -> Option<Unreadable> {
        let state = self.lock();
        if state.blocked.is_some() {
            Some(Unreadable::Blocked)
        } else if state.set_aside {
            Some(Unreadable::SetAside)
        } else {
            None
        }
    }

    /// Whether the newest piece of both roles, the one taken last as
    /// [`Self::remove_newest`] finds it, has the text `text` exactly.
    pub fn newest_is(&self, text: &str) -> bool {
        self.lock()
            .pieces
            .iter()
            .enumerate()
            .max_by_key(|(index, piece)| (piece.taken_at_ms, *index))
            .is_some_and(|(_, piece)| piece.text == text)
    }

    /// Whether the piece taken last of `role` has the text `text`
    /// ([`Self::newest_is`] within one collection). Disabled text doesn't
    /// count: the same text collected again is new text, which replaces it
    /// ([`disabled`]).
    pub fn newest_is_in(&self, text: &str, role: Role) -> bool {
        self.lock()
            .pieces
            .iter()
            .enumerate()
            .filter(|(_, piece)| piece.role == role && !piece.disabled)
            .max_by_key(|(index, piece)| (piece.taken_at_ms, *index))
            .is_some_and(|(_, piece)| piece.text == text)
    }

    /// How many pieces `role` holds, the disabled pieces too.
    pub fn count_of(&self, role: Role) -> usize {
        self.lock()
            .pieces
            .iter()
            .filter(|piece| piece.role == role)
            .count()
    }

    /// Every piece of both roles, each role's in its order.
    pub fn pieces(&self) -> Vec<CollectedPiece> {
        self.lock().pieces.clone()
    }

    /// The context pieces as a request carries them: text and
    /// application, in their order. Text pieces never go along as context,
    /// nor do disabled context pieces (`disabled`).
    pub fn context_pieces(&self) -> Vec<ContextPiece> {
        self.lock()
            .pieces
            .iter()
            .filter(|piece| piece.role == Role::Context && !piece.disabled)
            .map(|piece| ContextPiece {
                text: piece.text.clone(),
                app: piece.app_name.clone(),
            })
            .collect()
    }

    /// How many context pieces there are, with how many characters: what
    /// the overlay, the menu bar and the page show, as before there were
    /// two collections.
    pub fn tally(&self) -> Tally {
        tallies_of(&self.lock().pieces).context
    }

    /// How many pieces each role holds, with how many characters.
    pub fn tallies(&self) -> Tallies {
        tallies_of(&self.lock().pieces)
    }

    /// The same, without the text pieces a running dictation reserved
    /// ([`Self::take_at_end`]): what a dictation that starts now can still
    /// take, as its pill counts it.
    pub fn free_tallies(&self) -> Tallies {
        self.free_tallies_since(i64::MAX)
    }

    /// The same for a dictation whose recording began at `began_ms`
    /// (milliseconds since the Unix epoch): without the pieces that came
    /// back since, too ([`undo`]).
    pub fn free_tallies_since(&self, began_ms: i64) -> Tallies {
        let state = self.lock();
        let free: Vec<CollectedPiece> = state
            .pieces
            .iter()
            .filter(|piece| {
                (piece.role != Role::Text || !state.reserved.contains(&piece.id))
                    && !state.lately.waits_for_next(&piece.id, began_ms)
            })
            .cloned()
            .collect();
        tallies_of(&free)
    }

    /// What a dictation takes when its recording ends, read under one lock
    /// so that a piece moved meanwhile is taken once: the context pieces
    /// as a request carries them where `with_context` (else none), the
    /// context's tally, and the text pieces no other running dictation
    /// took, which this one reserves until it is over
    /// ([`Self::dictation_over`]). As [`Self::take_at_end_by`] with the
    /// text pieces along, as the factory's rule has them.
    pub fn take_at_end(&self, with_context: bool) -> TakenAtEnd {
        self.take_at_end_by(with_context, true)
    }

    /// [`Self::take_at_end`], with the text pieces along only where
    /// `with_text` (`workflow::PieceRule::along` of the exit's text rule):
    /// else it takes no text piece, new or disabled, reserves none and
    /// counts the new ones only, for its pill to show them staying behind
    /// ([`TakenAtEnd::text_left`]). The disabled context goes along with
    /// no dictation.
    pub fn take_at_end_by(&self, with_context: bool, with_text: bool) -> TakenAtEnd {
        self.take_at_end_since(i64::MAX, with_context, with_text)
    }

    /// [`Self::take_at_end_by`] for a recording that began at `began_ms`
    /// (milliseconds since the Unix epoch): a piece that was removed and
    /// came back since goes along with the next dictation, not with this
    /// one ([`undo`]).
    pub fn take_at_end_since(
        &self,
        began_ms: i64,
        with_context: bool,
        with_text: bool,
    ) -> TakenAtEnd {
        let mut state = self.lock();
        let here = |piece: &&CollectedPiece| !state.lately.waits_for_next(&piece.id, began_ms);
        let context: Vec<CollectedPiece> = state
            .pieces
            .iter()
            .filter(here)
            .filter(|piece| piece.role == Role::Context && !piece.disabled)
            .cloned()
            .collect();
        let text: Vec<CollectedPiece> = state
            .pieces
            .iter()
            .filter(here)
            .filter(|piece| {
                piece.role == Role::Text && !piece.disabled && !state.reserved.contains(&piece.id)
            })
            .cloned()
            .collect();
        if !with_text {
            return TakenAtEnd {
                tally: tallies_of(&context).context,
                context_ids: if with_context {
                    context.iter().map(|piece| piece.id.clone()).collect()
                } else {
                    Vec::new()
                },
                context: if with_context {
                    as_sent(&context)
                } else {
                    Vec::new()
                },
                text_left: tallies_of(&text).text,
                ..TakenAtEnd::default()
            };
        }
        // The disabled text, for a spoken instruction alone, which
        // works on it again (`disabled`); not reserved: it stays as it is.
        let disabled: Vec<CollectedPiece> = state
            .pieces
            .iter()
            .filter(here)
            .filter(|piece| piece.is_disabled_text())
            .cloned()
            .collect();
        state
            .reserved
            .extend(text.iter().map(|piece| piece.id.clone()));
        TakenAtEnd {
            tally: tallies_of(&context).context,
            context_ids: if with_context {
                context.iter().map(|piece| piece.id.clone()).collect()
            } else {
                Vec::new()
            },
            context: if with_context {
                as_sent(&context)
            } else {
                Vec::new()
            },
            text: TextPieces::of(text),
            disabled: TextPieces::of(disabled),
            text_left: Tally::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn remove_at(&self, state: &mut State, index: usize) -> Result<Removed, CollectionError> {
        refuse_if_blocked(state)?;
        let order = undo::order_now(state);
        let piece = state.pieces.remove(index);
        if let Err(error) = self.store(state) {
            state.pieces.insert(index, piece);
            return Err(error);
        }
        Ok(Removed::Pieces {
            removed: vec![piece.summary()],
            left: tallies_of(&state.pieces),
            removal: self.hold(state, vec![piece], order),
        })
    }

    /// Writes the state's pieces, or removes the file when there are none.
    fn store(&self, state: &State) -> Result<(), CollectionError> {
        if state.pieces.is_empty() {
            return self.file.remove().map_err(CollectionError::NotWritten);
        }
        let bytes = encode(&state.other, &state.pieces)?;
        self.file.write(&bytes).map_err(CollectionError::NotWritten)
    }
}

/// Where a dictation takes the collected pieces from when its recording
/// ends (`dictation_snapshot`): the app's one collection, or a fake. An
/// error is a reason without a text.
pub trait CollectedPieces: Send + Sync {
    /// The context pieces as a request carries them, in their order.
    fn context_pieces(&self) -> Result<Vec<ContextPiece>, String>;
    /// How many context pieces there are, with how many characters: numbers only,
    /// for the pill of a dictation (`collected_pill`), without reading a
    /// text out.
    fn tally(&self) -> Result<Tally, String>;
    /// How many pieces each collection holds, with how many characters,
    /// for the pill's two signs; by default the context alone.
    fn tallies(&self) -> Result<Tallies, String> {
        Ok(Tallies {
            text: Tally::default(),
            context: self.tally()?,
        })
    }
    /// The tallies without the text pieces a running dictation reserved
    /// ([`ContextCollection::free_tallies`]), for the pill of a dictation
    /// that starts; by default [`Self::tallies`].
    fn free_tallies(&self) -> Result<Tallies, String> {
        self.tallies()
    }
    /// What a dictation takes when its recording ends, under one lock
    /// ([`ContextCollection::take_at_end`]); by default the context alone,
    /// without text pieces.
    fn take_at_end(&self, with_context: bool) -> Result<TakenAtEnd, String> {
        Ok(TakenAtEnd {
            context: if with_context {
                self.context_pieces()?
            } else {
                Vec::new()
            },
            tally: self.tally()?,
            ..TakenAtEnd::default()
        })
    }
    /// [`Self::take_at_end`] with the text pieces along only where
    /// `with_text` ([`ContextCollection::take_at_end_by`]); by default
    /// [`Self::take_at_end`], whose text pieces are left out otherwise.
    fn take_at_end_by(&self, with_context: bool, with_text: bool) -> Result<TakenAtEnd, String> {
        let taken = self.take_at_end(with_context)?;
        if with_text {
            return Ok(taken);
        }
        Ok(TakenAtEnd {
            text_left: taken.text.tally(),
            text: TextPieces::default(),
            disabled: TextPieces::default(),
            ..taken
        })
    }
    /// [`Self::take_at_end_by`] for a recording that began at `began_ms`
    /// ([`ContextCollection::take_at_end_since`]); by default as if nothing
    /// had come back since.
    fn take_at_end_since(
        &self,
        began_ms: i64,
        with_context: bool,
        with_text: bool,
    ) -> Result<TakenAtEnd, String> {
        let _ = began_ms;
        self.take_at_end_by(with_context, with_text)
    }
}

/// What a dictation took when its recording ended.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TakenAtEnd {
    /// The context pieces as a request carries them; none where they don't
    /// go along.
    pub context: Vec<ContextPiece>,
    /// How many context pieces there were, with how many characters.
    pub tally: Tally,
    /// The text pieces it reserved.
    pub text: TextPieces,
    /// The disabled text, in its order, which only a spoken
    /// instruction alone works on again (`disabled`); not reserved.
    pub disabled: TextPieces,
    /// The ids of the context pieces in `context`, in their order: what
    /// becomes of them afterwards follows the exit's context rule
    /// ([`ContextCollection::context_over`]).
    pub context_ids: Vec<String>,
    /// The new text pieces it left behind, where its rule doesn't take
    /// text along ([`ContextCollection::take_at_end_by`]): for its pill.
    pub text_left: Tally,
}

impl CollectedPieces for ContextCollection {
    fn context_pieces(&self) -> Result<Vec<ContextPiece>, String> {
        Ok(ContextCollection::context_pieces(self))
    }

    fn take_at_end(&self, with_context: bool) -> Result<TakenAtEnd, String> {
        Ok(ContextCollection::take_at_end(self, with_context))
    }

    fn take_at_end_by(&self, with_context: bool, with_text: bool) -> Result<TakenAtEnd, String> {
        Ok(ContextCollection::take_at_end_by(
            self,
            with_context,
            with_text,
        ))
    }

    fn take_at_end_since(
        &self,
        began_ms: i64,
        with_context: bool,
        with_text: bool,
    ) -> Result<TakenAtEnd, String> {
        Ok(ContextCollection::take_at_end_since(
            self,
            began_ms,
            with_context,
            with_text,
        ))
    }

    fn tally(&self) -> Result<Tally, String> {
        Ok(ContextCollection::tally(self))
    }

    fn tallies(&self) -> Result<Tallies, String> {
        Ok(ContextCollection::tallies(self))
    }

    fn free_tallies(&self) -> Result<Tallies, String> {
        Ok(ContextCollection::free_tallies(self))
    }
}

/// No collection: one that couldn't be opened, or a run without one.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoCollection;

impl CollectedPieces for NoCollection {
    fn context_pieces(&self) -> Result<Vec<ContextPiece>, String> {
        Ok(Vec::new())
    }

    fn tally(&self) -> Result<Tally, String> {
        Ok(Tally::default())
    }
}

/// `pieces` as a request carries them: text and application.
fn as_sent(pieces: &[CollectedPiece]) -> Vec<ContextPiece> {
    pieces
        .iter()
        .map(|piece| ContextPiece {
            text: piece.text.clone(),
            app: piece.app_name.clone(),
        })
        .collect()
}

fn refuse_if_blocked(state: &State) -> Result<(), CollectionError> {
    match &state.blocked {
        Some(reason) => Err(CollectionError::Blocked(reason.clone())),
        None => Ok(()),
    }
}

fn nothing(state: &State) -> Removed {
    Removed::Nothing {
        left: tallies_of(&state.pieces),
    }
}

fn chars_of(text: &str) -> usize {
    text.chars().count()
}

fn tally_of(pieces: &[CollectedPiece]) -> Tally {
    Tally {
        pieces: pieces.len(),
        chars: pieces.iter().map(|piece| chars_of(&piece.text)).sum(),
    }
}

/// How many pieces of each role go along with the next dictation, with
/// how many characters: the disabled pieces don't (`disabled`).
fn tallies_of(pieces: &[CollectedPiece]) -> Tallies {
    let mut tallies = Tallies::default();
    for piece in pieces.iter().filter(|piece| !piece.disabled) {
        let tally = match piece.role {
            Role::Text => &mut tallies.text,
            Role::Context => &mut tallies.context,
        };
        tally.pieces += 1;
        tally.chars += chars_of(&piece.text);
    }
    tallies
}

/// The fields of a new file besides its pieces.
fn new_file_fields() -> Map<String, Value> {
    let mut other = Map::new();
    other.insert(VERSION_KEY.to_string(), Value::from(FILE_VERSION));
    other
}

/// An id none of `pieces` has, nor one that can still come back: 16 random
/// hexadecimal digits.
fn fresh_id(pieces: &[CollectedPiece], lately: &undo::Lately) -> String {
    let mut counter = pieces.len() as u64;
    loop {
        let mut bytes = [0u8; 8];
        let number = match getrandom::fill(&mut bytes) {
            Ok(()) => u64::from_le_bytes(bytes),
            // Without randomness, a number counted up from the pieces'
            // count, still checked against every id.
            Err(_) => {
                counter += 1;
                counter
            }
        };
        let id = format!("{number:016x}");
        if pieces.iter().all(|piece| piece.id != id) && !lately.holds(&id) {
            return id;
        }
    }
}

/// What a file held that could be read.
struct Parsed {
    pieces: Vec<CollectedPiece>,
    other: Map<String, Value>,
    dropped: usize,
}

/// Reads a file's bytes. A piece that can't be read is left out and
/// counted; an error (nothing can be read) says why without the contents:
/// serde's messages can quote them, so only where a file broke is said.
fn parse(bytes: &[u8]) -> Result<Parsed, String> {
    if bytes.is_empty() {
        return Err("it is empty".to_string());
    }
    let mut other = match serde_json::from_slice::<Value>(bytes) {
        Err(error) => {
            return Err(format!(
                "no JSON object at line {}, column {}",
                error.line(),
                error.column()
            ))
        }
        Ok(Value::Object(object)) => object,
        Ok(_) => return Err("it holds no JSON object".to_string()),
    };
    let listed = match other.remove(PIECES_KEY) {
        Some(Value::Array(listed)) => listed,
        _ => return Err("it holds no list of pieces".to_string()),
    };
    let listed_count = listed.len();
    let mut pieces: Vec<CollectedPiece> = Vec::with_capacity(listed_count);
    for value in listed {
        let Ok(mut piece) = serde_json::from_value::<CollectedPiece>(value) else {
            continue;
        };
        if pieces.iter().any(|earlier| earlier.id == piece.id) {
            piece.id = fresh_id(&pieces, &undo::Lately::default());
        }
        pieces.push(piece);
    }
    let dropped = listed_count - pieces.len();
    if pieces.is_empty() && dropped > 0 {
        return Err(format!("none of its {dropped} pieces can be read"));
    }
    other
        .entry(VERSION_KEY)
        .or_insert_with(|| Value::from(FILE_VERSION));
    Ok(Parsed {
        pieces,
        other,
        dropped,
    })
}

/// The file's bytes: its other fields and its pieces.
fn encode(
    other: &Map<String, Value>,
    pieces: &[CollectedPiece],
) -> Result<Vec<u8>, CollectionError> {
    #[derive(Serialize)]
    struct File<'a> {
        #[serde(flatten)]
        other: &'a Map<String, Value>,
        pieces: &'a [CollectedPiece],
    }
    serde_json::to_vec_pretty(&File { other, pieces })
        .map_err(|_| CollectionError::NotWritten("the pieces can't be encoded".to_string()))
}

pub mod disabled;
pub mod listing;
pub mod roles;
pub mod text;
pub mod undo;

pub use disabled::{AfterUse, MarkedDisabled, AFTER_USE};
pub use roles::Moved;
pub use text::{
    as_last_text, dictation_parts, dictation_text, join_as, join_parts, spoken_text, Outcome,
    PartKind, SpokenPart, TextPart, TextPieces, BETWEEN_PARTS,
};
pub use undo::{BroughtBack, RemovedPieces};

#[cfg(test)]
mod tests;
