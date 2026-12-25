//! DanyWhere: the changes of a piece's place among the two collections,
//! text and context ([`Role`]): moving a piece to the other one (it goes to
//! that one's end), up or down within its own, and removing all of one.
//!
//! The pieces of both lie in one list, in the order of each collection; a
//! piece's role says which one it belongs to. Every change runs under the
//! collection's lock, so two changes at once never lose one, and returns
//! what to tell the person, as [`ContextCollection::add`] and the removals
//! do; a change that can't be written leaves everything as it was.

use super::{
    nothing, refuse_if_blocked, tallies_of, undo, CollectedPiece, CollectionError,
    ContextCollection, PieceSummary, Removed, Role, State, Tallies,
};

/// What a move did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Moved {
    /// The piece is in its new place, in the collection and on the disk.
    Piece { piece: PieceSummary, left: Tallies },
    /// No piece with that id, already in that role, or already first or
    /// last of its role: nothing changed.
    Nothing { left: Tallies },
}

/// Which way within its role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Up,
    Down,
}

impl ContextCollection {
    /// Moves the piece with the id `id` to `role`'s end.
    pub fn move_to(&self, id: &str, role: Role) -> Result<Moved, CollectionError> {
        let mut state = self.lock();
        let Some(index) = state
            .pieces
            .iter()
            .position(|piece| piece.id == id && piece.role != role)
        else {
            return Ok(unmoved(&state));
        };
        refuse_if_blocked(&state)?;
        let before = state.pieces.clone();
        let mut piece = state.pieces.remove(index);
        piece.role = role;
        // In its other role it is new (`disabled`).
        piece.disabled = false;
        state.pieces.push(piece);
        self.keep_or_undo(&mut state, before, id)
    }

    /// Puts the piece with the id `id` into `role` at `index` among that
    /// role's pieces (0: first; past the last: last), from the same role or
    /// the other: what dragging it on the page does. Its place is where it
    /// would be once it left its old one.
    pub fn place(&self, id: &str, role: Role, index: usize) -> Result<Moved, CollectionError> {
        let mut state = self.lock();
        let Some(from) = state.pieces.iter().position(|piece| piece.id == id) else {
            return Ok(unmoved(&state));
        };
        let mut pieces = state.pieces.clone();
        let mut piece = pieces.remove(from);
        // Into the other role it comes new (`disabled`); within its own it
        // stays as it was.
        if piece.role != role {
            piece.disabled = false;
        }
        piece.role = role;
        let of_role: Vec<usize> = pieces
            .iter()
            .enumerate()
            .filter(|(_, other)| other.role == role)
            .map(|(at, _)| at)
            .collect();
        let to = match of_role.get(index) {
            Some(&at) => at,
            None => of_role.last().map_or(pieces.len(), |&last| last + 1),
        };
        pieces.insert(to, piece);
        if pieces == state.pieces {
            return Ok(unmoved(&state));
        }
        refuse_if_blocked(&state)?;
        let before = std::mem::replace(&mut state.pieces, pieces);
        self.keep_or_undo(&mut state, before, id)
    }

    /// Moves the piece with the id `id` one place up within its role, ahead
    /// of the piece of its role before it.
    pub fn move_up(&self, id: &str) -> Result<Moved, CollectionError> {
        self.shift(id, Way::Up)
    }

    /// Moves the piece with the id `id` one place down within its role,
    /// behind the piece of its role after it.
    pub fn move_down(&self, id: &str) -> Result<Moved, CollectionError> {
        self.shift(id, Way::Down)
    }

    /// Removes every piece of `role`; the other role's stay. With the last
    /// piece of both the file goes.
    pub fn remove_role(&self, role: Role) -> Result<Removed, CollectionError> {
        let mut state = self.lock();
        if state.pieces.iter().all(|piece| piece.role != role) {
            return Ok(nothing(&state));
        }
        refuse_if_blocked(&state)?;
        let order = undo::order_now(&state);
        let before = std::mem::take(&mut state.pieces);
        let (removed, kept): (Vec<_>, Vec<_>) =
            before.iter().cloned().partition(|piece| piece.role == role);
        state.pieces = kept;
        if let Err(error) = self.store(&state) {
            state.pieces = before;
            return Err(error);
        }
        Ok(Removed::Pieces {
            removed: removed.iter().map(|piece| piece.summary()).collect(),
            left: tallies_of(&state.pieces),
            removal: self.hold(&mut state, removed, order),
        })
    }

    fn shift(&self, id: &str, way: Way) -> Result<Moved, CollectionError> {
        let mut state = self.lock();
        let Some(index) = state.pieces.iter().position(|piece| piece.id == id) else {
            return Ok(unmoved(&state));
        };
        let role = state.pieces[index].role;
        let same_role = |other: &usize| state.pieces[*other].role == role;
        let neighbour = match way {
            Way::Up => (0..index).rev().find(same_role),
            Way::Down => (index + 1..state.pieces.len()).find(same_role),
        };
        let Some(neighbour) = neighbour else {
            return Ok(unmoved(&state));
        };
        refuse_if_blocked(&state)?;
        let before = state.pieces.clone();
        state.pieces.swap(index, neighbour);
        self.keep_or_undo(&mut state, before, id)
    }

    /// Writes the state as it is now and says what moved, or puts `before`
    /// back when it can't be written.
    fn keep_or_undo(
        &self,
        state: &mut State,
        before: Vec<CollectedPiece>,
        id: &str,
    ) -> Result<Moved, CollectionError> {
        if let Err(error) = self.store(state) {
            state.pieces = before;
            return Err(error);
        }
        match state.pieces.iter().find(|piece| piece.id == id) {
            Some(piece) => Ok(Moved::Piece {
                piece: piece.summary(),
                left: tallies_of(&state.pieces),
            }),
            None => Ok(unmoved(state)),
        }
    }
}

fn unmoved(state: &State) -> Moved {
    Moved::Nothing {
        left: tallies_of(&state.pieces),
    }
}

#[cfg(test)]
mod tests;
