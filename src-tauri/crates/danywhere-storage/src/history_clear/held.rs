//! A clearing's step held by a test: for a test that wants to know what a
//! dictation does while a clearing holds History's database, without a
//! clearing so large, or a machine so busy, that its step takes long
//! enough by chance.

use rusqlite::Connection;

use super::write_turn::{only_reads, Step};
use crate::history::HistoryManager;

/// What of History a held step keeps from everybody else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// Every write; what is there can be read, as during most of a step.
    Writes,
    /// Reading too, as while a step's changes no longer fit into SQLite's
    /// memory, or go into the file at its end.
    Everything,
}

/// A step of a clearing under way until this is dropped: it has the turn
/// (`write_turn`) and the database's lock, and changes nothing.
#[must_use = "the step is over when this is dropped"]
pub struct HeldStep<'a> {
    conn: Connection,
    _step: Step<'a>,
}

impl HistoryManager {
    /// Holds History as a clearing's step under way does, keeping `held`
    /// from everybody else, until the guard is dropped.
    pub fn hold_as_a_clearing(&self, held: Held) -> HeldStep<'_> {
        let conn = self.get_connection().expect("a connection to History");
        let step = self.write_turn.begin_step();
        only_reads(&conn, false).expect("a connection that may write");
        conn.execute_batch(match held {
            Held::Writes => "BEGIN IMMEDIATE",
            Held::Everything => "BEGIN EXCLUSIVE",
        })
        .expect("the database's lock");
        HeldStep { conn, _step: step }
    }
}

impl Drop for HeldStep<'_> {
    /// The database first, then the turn.
    fn drop(&mut self) {
        let _ = self.conn.execute_batch("ROLLBACK");
    }
}
