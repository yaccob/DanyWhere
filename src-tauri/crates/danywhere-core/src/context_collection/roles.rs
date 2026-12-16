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
    nothing, refuse_if_blocked, tallies_of, CollectionError, ContextCollection, PieceSummary,
    Removed, Role, State, Tallies,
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
        let _ = (id, role); // STUB
        Ok(Moved::Nothing {
            left: self.tallies(),
        })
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

    /// Removes every piece of `role`; the other role's stay.
    pub fn remove_role(&self, role: Role) -> Result<Removed, CollectionError> {
        let _ = role; // STUB
        self.remove_all()
    }

    fn shift(&self, id: &str, way: Way) -> Result<Moved, CollectionError> {
        let _ = (id, way); // STUB
        Ok(Moved::Nothing {
            left: self.tallies(),
        })
    }
}

#[allow(dead_code)] // STUB
fn unmoved(state: &State) -> Moved {
    Moved::Nothing {
        left: tallies_of(&state.pieces),
    }
}

#[allow(dead_code)] // STUB
fn unused(state: &State) -> Result<Removed, CollectionError> {
    refuse_if_blocked(state)?;
    Ok(nothing(state))
}

#[cfg(test)]
mod tests;
