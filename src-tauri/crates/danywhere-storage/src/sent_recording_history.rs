//! DanyWhere: the servers that got an entry's recording, kept apart from
//! its versions in the column `recording_servers` (JSON: a list of
//! `danywhere_core::sent_recording::RecordingServer`), so that History's
//! line "Sent" names them whatever becomes of the versions whose steps said
//! so. Who is kept is the core's (`sent_recording::keep`); this reads and
//! writes the column.
//!
//! An older build doesn't read the column and leaves it as it is, whatever
//! it does to the stack; it goes with the entry's row.

use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension, Row};

use danywhere_core::sent_recording::{self, RecordingServer};

/// The column, one of `history::ADDED_COLUMNS`.
pub const RECORDING_SERVERS_COLUMN: &str = "recording_servers";

/// What the column of `row` holds: nothing where it is NULL. Where it
/// can't be read (a later build's) the list is empty and the flag says that
/// the entry doesn't know which servers got the recording, which the log
/// says too; the column itself stays as it is.
pub fn servers_from_row(row: &Row<'_>) -> rusqlite::Result<(Vec<RecordingServer>, bool)> {
    let Some(json) = row.get::<_, Option<String>>(RECORDING_SERVERS_COLUMN)? else {
        return Ok((Vec::new(), false));
    };
    Ok(match serde_json::from_str(&json) {
        Ok(servers) => (servers, false),
        Err(e) => {
            log::warn!(
                "Can't read an entry's {RECORDING_SERVERS_COLUMN} ({e}); History says it isn't known"
            );
            (Vec::new(), true)
        }
    })
}

/// Keeps `more` with what the column of entry `id` holds (`sent_recording::
/// keep`), and writes it where that changed. A column that can't be read is
/// left as it is.
pub fn keep_servers(
    conn: &Connection,
    id: i64,
    more: impl IntoIterator<Item = RecordingServer>,
) -> Result<()> {
    let stored: Option<Option<String>> = conn
        .query_row(
            &format!("SELECT {RECORDING_SERVERS_COLUMN} FROM transcription_history WHERE id = ?1"),
            params![id],
            |row| row.get(0),
        )
        .optional()?;
    let Some(stored) = stored else {
        return Ok(());
    };
    let kept: Vec<RecordingServer> = match stored {
        None => Vec::new(),
        Some(json) => match serde_json::from_str(&json) {
            Ok(kept) => kept,
            Err(e) => {
                log::warn!(
                    "Leaving an entry's {RECORDING_SERVERS_COLUMN} as it is, it can't be read ({e})"
                );
                return Ok(());
            }
        },
    };
    if let Some(servers) = sent_recording::keep(&kept, more) {
        conn.execute(
            &format!(
                "UPDATE transcription_history SET {RECORDING_SERVERS_COLUMN} = ?1 WHERE id = ?2"
            ),
            params![serde_json::to_string(&servers)?, id],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
