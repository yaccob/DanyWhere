//! DanyWhere: recordings that no History entry names. A dictation's
//! recording is saved as soon as its recording stops, and its entry only
//! once it is transcribed and post-processed
//! (`dictation_flow::finish_dictation`). A dictation cancelled in between
//! deletes its recording ([`HistoryManager::discard_recording`]); one cut
//! off by a quit, a crash or an update's restart leaves it behind, and
//! the next start gives it an entry of its own
//! ([`HistoryManager::keep_recordings_without_entry`]), never deleting it:
//! it may be all that is left of that dictation. DanyWhere: from the end of
//! the recording on, what is known of the dictation waits in a note next to
//! the recording until the entry is saved ([`HistoryManager::keep_note`],
//! `dictation_flow::in_progress`): its text, its profile and end, its
//! window, its spoken instruction and whether post-processing was asked
//! for; that entry takes them. Once the dictation's entry is made it goes
//! into the note as a whole, before its text goes in and before it is saved
//! (`dictation_flow::saving`), and stays there where it couldn't be saved
//! ([`HistoryManager::keep_unsaved`]); the next start saves it as it was,
//! with all History keeps beside it in the same write
//! ([`HistoryManager::insert_new`]), also where its recording was lost, and
//! the note stays until a start could. A version before kept only the text,
//! which a start still reads.

use std::collections::HashSet;
use std::path::Path;

use anyhow::Result;
use danywhere_core::dictation_context::EntryWindowContext;
use danywhere_core::dictation_flow::in_progress::DictationNote;
use danywhere_core::dictation_record::DictationRecord;
use danywhere_core::history_entry::{HistoryEntry, NewEntry};
use log::{info, warn};

use crate::history::{remove_recording_file, spoken_instruction_file_name, HistoryManager};
use crate::recording::names::time_in_name;

/// A file in the recordings folder: its name, when it was last written
/// (Unix seconds), if that can be read, and whether it is empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordingFile {
    pub name: String,
    pub modified: Option<i64>,
    /// DanyWhere: no bytes. A recording's name is taken by creating its
    /// file empty (`recording::names::take_recording_name`); one that stays
    /// empty holds no audio, since even a recording without samples has
    /// its headers.
    pub empty: bool,
}

/// The recordings among `files` that no entry names (`named`), from before
/// this start, oldest first, each with the time it was recorded: the time
/// in its name (`handy-<seconds>` or `handy-<seconds>-<n>`), else when it
/// was last written. From before this start are the files that lay in the
/// folder when History opened (`there_before`, their names,
/// [`names_in`]), never by their time: a start in the very second in which
/// the app before it ended finds its recording, and one this start's own
/// dictation saves in that second stays that dictation's. Left alone: the
/// audio of spoken instructions, unfinished `.partial` files, anything that
/// is no recording, an empty file ([`empty_names_left`]) and a file whose
/// time can't be told.
pub fn recordings_without_entry(
    files: &[RecordingFile],
    named: &HashSet<String>,
    there_before: &HashSet<String>,
) -> Vec<(String, i64)> {
    let mut found: Vec<(String, i64)> = unnamed_before(files, named, there_before)
        .filter(|(file, _)| !file.empty)
        .map(|(file, time)| (file.name.clone(), time))
        .collect();
    found.sort_by(|a, b| (a.1, &a.0).cmp(&(b.1, &b.0)));
    found
}

/// DanyWhere: the empty recordings among `files` that no entry names, from
/// before this start (`there_before`), with a name DanyWhere gives
/// (`handy-….opus`): names taken by a dictation whose save never wrote its
/// audio, since the app ended first. Nothing is lost with them.
pub fn empty_names_left(
    files: &[RecordingFile],
    named: &HashSet<String>,
    there_before: &HashSet<String>,
) -> Vec<String> {
    unnamed_before(files, named, there_before)
        .filter(|(file, _)| {
            file.empty
                && file.name.starts_with("handy-")
                && file
                    .name
                    .ends_with(&format!(".{}", crate::recording::RECORDING_EXTENSION))
        })
        .map(|(file, _)| file.name.clone())
        .collect()
}

/// DanyWhere: the recordings that no entry names and whose note, among
/// `files`, is from before this start (`there_before`), but that have no
/// audio: none was written, or it was lost; oldest first, each with its
/// time.
fn notes_without_recording(
    files: &[RecordingFile],
    named: &HashSet<String>,
    there_before: &HashSet<String>,
) -> Vec<(String, i64)> {
    let mut found: Vec<(String, i64)> = files
        .iter()
        .filter(|file| there_before.contains(&file.name))
        .filter_map(|file| Some((file.name.strip_suffix(NOTE_SUFFIX)?, file.modified)))
        .filter(|(recording, _)| {
            !named.contains(*recording)
                && !files
                    .iter()
                    .any(|file| file.name == *recording && !file.empty)
        })
        .filter_map(|(recording, modified)| {
            let time = time_in_name(recording).or(modified)?;
            Some((recording.to_string(), time))
        })
        .collect();
    found.sort_by(|a, b| (a.1, &a.0).cmp(&(b.1, &b.0)));
    found
}

/// The recordings among `files` that no entry names and that were
/// `there_before` this start, each with the time it was recorded.
fn unnamed_before<'a>(
    files: &'a [RecordingFile],
    named: &'a HashSet<String>,
    there_before: &'a HashSet<String>,
) -> impl Iterator<Item = (&'a RecordingFile, i64)> + 'a {
    files
        .iter()
        .filter(|file| {
            is_recording(&file.name)
                && there_before.contains(&file.name)
                && !named.contains(&file.name)
        })
        .filter_map(|file| Some((file, time_in_name(&file.name).or(file.modified)?)))
}

/// A dictation's recording: Opus, or WAV from before Opus; not the audio
/// of a spoken instruction, which belongs to its dictation's recording.
fn is_recording(name: &str) -> bool {
    let path = Path::new(name);
    let audio = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("opus") || extension.eq_ignore_ascii_case("wav")
        });
    let instruction = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .is_some_and(|stem| stem.ends_with("-instruction"));
    audio && !instruction
}

/// DanyWhere: the end of the file in which a version before kept a
/// dictation's bare transcript next to its recording until its entry was
/// saved (review finding 12); the note ([`NOTE_SUFFIX`]) took its place, and
/// a start still reads one that was left. Not audio, so it is never taken
/// for a recording.
const TRANSCRIPT_SUFFIX: &str = ".transcript.txt";

/// The file that keeps the transcript of recording `recording`:
/// `handy-1764180000.opus` → `handy-1764180000.opus.transcript.txt`.
pub fn transcript_file_name(recording: &str) -> String {
    format!("{recording}{TRANSCRIPT_SUFFIX}")
}

/// DanyWhere: the end of the file that keeps what is known of a dictation
/// next to its recording until its entry is saved, as JSON
/// (`danywhere_core::dictation_flow::in_progress::DictationNote`,
/// [`HistoryManager::keep_note`]). It replaced the bare transcript
/// ([`TRANSCRIPT_SUFFIX`]), which a version before left and the next start
/// still reads.
const NOTE_SUFFIX: &str = ".note.json";

/// The file that keeps the note of recording `recording`:
/// `handy-1764180000.opus` → `handy-1764180000.opus.note.json`.
pub fn note_file_name(recording: &str) -> String {
    format!("{recording}{NOTE_SUFFIX}")
}

/// Writes `note` beside the recording `recording` in `dir`: to a file of
/// its own first, then renamed, so a crash leaves the old note or the new.
pub fn write_note(dir: &Path, recording: &str, note: &DictationNote) -> Result<()> {
    let path = dir.join(note_file_name(recording));
    let partial = dir.join(format!("{}.partial", note_file_name(recording)));
    std::fs::write(&partial, serde_json::to_vec(note)?)?;
    std::fs::rename(&partial, &path)?;
    Ok(())
}

/// The names of the files the recordings folder `dir` holds: taken as
/// History opens, before this start saves anything there, they say which
/// recordings are from before it ([`recordings_without_entry`]). Where the
/// folder can't be read none is, and the next start looks again.
pub(crate) fn names_in(dir: &Path) -> HashSet<String> {
    match std::fs::read_dir(dir) {
        Ok(files) => files
            .filter_map(|file| Some(file.ok()?.file_name().to_string_lossy().into_owned()))
            .collect(),
        Err(e) => {
            warn!("Couldn't look for recordings from before this start: {e}");
            HashSet::new()
        }
    }
}

/// What the recordings folder `dir` holds, with when each file was last
/// written.
fn files_in(dir: &Path) -> Result<Vec<RecordingFile>> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let metadata = match entry.metadata() {
            Ok(metadata) if metadata.is_file() => metadata,
            _ => continue,
        };
        let modified = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .and_then(|since| i64::try_from(since.as_secs()).ok());
        files.push(RecordingFile {
            name: entry.file_name().to_string_lossy().into_owned(),
            modified,
            empty: metadata.len() == 0,
        });
    }
    Ok(files)
}

impl HistoryManager {
    /// Deletes the recording `file_name` of a dictation that was cancelled
    /// before an entry named it, if it is there; whether it is gone.
    pub fn discard_recording(&self, file_name: &str) -> bool {
        // DanyWhere: and its transcript, if one was kept, and the audio of
        // its spoken instruction, which is written before the entry.
        self.drop_kept(file_name);
        remove_recording_file(
            self.recordings_dir(),
            &spoken_instruction_file_name(file_name),
        );
        remove_recording_file(self.recordings_dir(), file_name)
    }

    /// DanyWhere: drops the note kept for recording `file_name`
    /// ([`Self::keep_note`]) and a transcript a version before kept, if
    /// there is one: its entry is saved, or its dictation cancelled.
    pub(crate) fn drop_kept(&self, file_name: &str) {
        remove_recording_file(self.recordings_dir(), &note_file_name(file_name));
        remove_recording_file(self.recordings_dir(), &transcript_file_name(file_name));
    }

    /// DanyWhere: keeps what is known of the dictation whose recording is
    /// `file_name`, `note`, next to that recording until its entry is saved.
    /// A quit, a crash or an update's restart before the entry then leaves
    /// it with the recording, and the next start's entry for the recording
    /// takes it ([`Self::keep_recordings_without_entry`]).
    pub fn keep_note(&self, file_name: &str, note: &DictationNote) -> Result<()> {
        write_note(self.recordings_dir(), file_name, note)
    }

    /// DanyWhere: keeps `new`, which couldn't be saved, in the note of its
    /// recording, for the next start. A note that holds the entry already
    /// (`dictation_flow::saving`) stays as it is: it may say more by now,
    /// how the text went in while the entry waited to be saved. The error of
    /// the save is the one told; one of the note is only logged, and the
    /// note stays as it was.
    pub(crate) fn keep_unsaved(&self, new: &NewEntry<'_>) {
        let file_name = new.entry.file_name.clone();
        let kept = self.read_note(&file_name).unwrap_or_default();
        if kept.unsaved.is_some() {
            info!("The next start saves the entry of {file_name}, which its note has");
            return;
        }
        let note = DictationNote {
            unsaved: Some(Box::new(HistoryEntry {
                // Its instruction's audio isn't kept without its entry.
                spoken_instruction_file: None,
                ..new.entry.clone()
            })),
            pieces: new.pieces.to_vec(),
            text_pieces: new.text_pieces.cloned(),
            ..kept
        };
        match self.keep_note(&file_name, &note) {
            Ok(()) => info!("The next start saves the entry of {file_name}, kept in its note"),
            Err(e) => warn!("Couldn't keep the unsaved entry of {file_name} in its note: {e}"),
        }
    }

    /// DanyWhere: the note kept for recording `file_name`, if one is there
    /// and can be read; one that can't counts as none, with a warning that
    /// doesn't quote it.
    pub fn read_note(&self, file_name: &str) -> Option<DictationNote> {
        let bytes = std::fs::read(self.recordings_dir().join(note_file_name(file_name))).ok()?;
        match serde_json::from_slice(&bytes) {
            Ok(note) => Some(note),
            Err(e) => {
                // Its line and column only: serde's message may quote it.
                warn!(
                    "The note kept for {file_name} can't be read ({:?} at line {}, column {}); its entry is made without it",
                    e.classify(),
                    e.line(),
                    e.column()
                );
                None
            }
        }
    }

    /// DanyWhere: whether a note is there for recording `file_name` whose
    /// file can't be read now (another program holds it, the disk failed):
    /// the recording waits for a start that can, since an entry made
    /// without the note would lose what it says.
    fn note_out_of_reach(&self, file_name: &str) -> bool {
        match std::fs::read(self.recordings_dir().join(note_file_name(file_name))) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                warn!("The note kept for {file_name} can't be read now ({e}); the next start looks again");
                true
            }
            _ => false,
        }
    }

    /// DanyWhere: whether the note kept for recording `file_name` holds a
    /// whole entry (`DictationNote::unsaved`), or may: also one that can't
    /// be read, or whose entry has a form this version doesn't know.
    fn note_may_hold_an_entry(&self, file_name: &str) -> bool {
        match std::fs::read(self.recordings_dir().join(note_file_name(file_name))) {
            Err(e) => e.kind() != std::io::ErrorKind::NotFound,
            Ok(bytes) => serde_json::from_slice::<serde_json::Value>(&bytes)
                .map_or(true, |note| !note["unsaved"].is_null()),
        }
    }

    /// DanyWhere: keeps the transcript `text` next to the recording
    /// `file_name` as a version before the note did (review finding 12), so
    /// a test can leave what that version left.
    #[cfg(any(test, feature = "test-support"))]
    pub fn keep_transcript(&self, file_name: &str, text: &str) -> Result<()> {
        let path = self.recordings_dir().join(transcript_file_name(file_name));
        let partial = self
            .recordings_dir()
            .join(format!("{}.partial", transcript_file_name(file_name)));
        std::fs::write(&partial, text)?;
        std::fs::rename(&partial, &path)?;
        Ok(())
    }

    /// Gives every recording that no entry names and that was there when
    /// History opened an entry of its own: without a transcript where its
    /// note has none, at the time it was recorded, so it can be played and
    /// transcribed again instead of staying on disk unseen. Only
    /// when `history.db` was there before it was opened: a new database
    /// names no recording yet, and the ones in the folder may belong to a
    /// database that was set aside. The entries it made.
    pub fn keep_recordings_without_entry(&self) -> Result<Vec<HistoryEntry>> {
        let Some(there_before) = self.there_before() else {
            return Ok(Vec::new());
        };
        let mut named = self.named_files()?;
        let files = files_in(self.recordings_dir())?;
        let found = recordings_without_entry(&files, &named, there_before);
        let mut made = Vec::new();
        for (file_name, time) in found {
            if self.note_out_of_reach(&file_name) {
                continue;
            }
            // DanyWhere: with what its note says of it, if the dictation
            // got that far before the app ended; else with the transcript a
            // version before kept (review finding 12), if any.
            let note = self.read_note(&file_name).unwrap_or_else(|| {
                DictationNote::default().with_text(
                    &std::fs::read_to_string(
                        self.recordings_dir().join(transcript_file_name(&file_name)),
                    )
                    .unwrap_or_default(),
                )
            });
            made.extend(self.give_entry(file_name, time, &note, &mut named));
        }
        // DanyWhere: a finished dictation whose recording couldn't be saved
        // is all in its note.
        for (file_name, time) in notes_without_recording(&files, &named, there_before) {
            let note = self.read_note(&file_name).unwrap_or_default();
            if note.unsaved.is_some() {
                made.extend(self.give_entry(file_name, time, &note, &mut named));
            }
        }
        // DanyWhere: a name taken by a save that never wrote its audio.
        for empty in empty_names_left(&files, &named, there_before) {
            if remove_recording_file(self.recordings_dir(), &empty) {
                info!("Removed the empty recording {empty}, whose audio was never written");
            }
        }
        self.drop_transcripts_left(&files, &named, there_before);
        if !made.is_empty() {
            info!(
                "Gave {} recording(s) left without an entry an entry to transcribe again",
                made.len()
            );
        }
        Ok(made)
    }

    /// DanyWhere: saves the entry `note` says of the recording `file_name`,
    /// recorded at `time`, with what History keeps beside it, and counts its
    /// file among those `named`; `None` where it can't be saved now.
    fn give_entry(
        &self,
        file_name: String,
        time: i64,
        note: &DictationNote,
        named: &mut HashSet<String>,
    ) -> Option<HistoryEntry> {
        let mut entry = entry_for(file_name.clone(), time, note);
        // Written beside the recording before the entry's save, if the app
        // got that far.
        if note.unsaved.is_some() && entry.spoken_instruction_file.is_none() {
            entry.spoken_instruction_file = Some(spoken_instruction_file_name(&file_name))
                .filter(|audio| self.recordings_dir().join(audio).is_file());
        }
        let inserted = self.insert_new(&NewEntry {
            pieces: &note.pieces,
            text_pieces: note.text_pieces.as_ref(),
            ..NewEntry::alone(&entry)
        });
        match inserted {
            Ok(entry) => {
                let entry = entry?;
                named.insert(entry.file_name.clone());
                Some(self.read_back(entry))
            }
            Err(e) => {
                warn!("Couldn't give the recording {file_name} an entry: {e}");
                None
            }
        }
    }

    /// DanyWhere: `entry`, just made, as History has it now; as it was
    /// where it can't be read back.
    fn read_back(&self, entry: HistoryEntry) -> HistoryEntry {
        self.get_connection()
            .and_then(|conn| HistoryManager::entry_with_conn(&conn, entry.id))
            .unwrap_or_else(|e| {
                warn!(
                    "Couldn't read the entry made for {} back: {e}",
                    entry.file_name
                );
                entry
            })
    }

    /// DanyWhere: drops the notes and transcripts kept from before this
    /// start (`there_before`) whose recording an entry names now, or which
    /// have no recording: nothing else would. One whose recording couldn't
    /// get an entry stays for the next start, and so does one without a
    /// recording that holds a whole entry or may
    /// ([`Self::note_may_hold_an_entry`]), until that is saved.
    fn drop_transcripts_left(
        &self,
        files: &[RecordingFile],
        named: &HashSet<String>,
        there_before: &HashSet<String>,
    ) {
        for file in files {
            let Some(recording) = file
                .name
                .strip_suffix(NOTE_SUFFIX)
                .or_else(|| file.name.strip_suffix(TRANSCRIPT_SUFFIX))
            else {
                continue;
            };
            let recording_there = files
                .iter()
                .any(|other| other.name == recording && !other.empty);
            let over = named.contains(recording)
                || (!recording_there && !self.note_may_hold_an_entry(recording));
            let from_before = there_before.contains(&file.name) || there_before.contains(recording);
            if from_before && over {
                self.drop_kept(recording);
            }
        }
    }

    /// Every file an entry names: its recording, and the audio of its
    /// spoken instruction; an entry hidden by a clearing too.
    fn named_files(&self) -> Result<HashSet<String>> {
        let conn = self.get_connection()?;
        let mut statement =
            conn.prepare("SELECT file_name, spoken_instruction_file FROM transcription_history")?;
        let rows = statement.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
        })?;
        let mut named = HashSet::new();
        for row in rows {
            let (recording, instruction) = row?;
            named.insert(recording);
            named.extend(instruction);
        }
        // DanyWhere: and those of entries a clearing hid and couldn't
        // finish yet, which never come back (`history_clear`).
        named.extend(crate::history_clear::files_waiting(&conn)?);
        Ok(named)
    }
}

/// The entry of a recording left without one, recorded at `time` (Unix
/// seconds), with what the `note` kept for it says: its text (with none, as
/// after a failed transcription), whether post-processing was asked for,
/// its profile and end, its spoken instruction and its window. An entry that
/// was made and not saved is in the note as it was to be
/// ([`DictationNote::unsaved`]), with its own time and its own word on what
/// was sent where.
fn entry_for(file_name: String, time: i64, note: &DictationNote) -> HistoryEntry {
    let in_window = |context: EntryWindowContext| match note.window_app() {
        Some(app) => EntryWindowContext {
            window_app_id: Some(app.app_id),
            window_app_name: Some(app.app_name),
            window_title: app.title,
            ..context
        },
        None => context,
    };
    if let Some(unsaved) = &note.unsaved {
        let mut entry = HistoryEntry {
            id: 0,
            file_name,
            ..(**unsaved).clone()
        };
        // A note an earlier version wrote has the window beside it only.
        if entry.window_context.app().is_none() {
            entry.window_context = in_window(entry.window_context);
        }
        return entry;
    }
    let transcript = note.text.as_deref().unwrap_or_default();
    HistoryEntry {
        text_parts: Vec::new(),
        id: 0,
        file_name,
        timestamp: time,
        saved: false,
        title: String::new(),
        transcription_text: transcript.to_string(),
        post_processed_text: None,
        post_process_prompt: None,
        post_process_requested: note.post_process_requested,
        own_post_process_requested: None,
        source_name: None,
        language: None,
        language_source: None,
        transcription_model: None,
        recording_removed: false,
        recording_not_saved: false,
        versions: danywhere_core::history_versions::versions_of_new_entry(
            transcript,
            None,
            Some(time.saturating_mul(1000)),
            None,
        ),
        window_context: in_window(Default::default()),
        spoken_instruction: note.instruction.clone(),
        spoken_instruction_file: None,
        selection: None,
        dictation: record_of(note, time),
        recording_servers: Vec::new(),
        recording_servers_unreadable: false,
    }
}

/// DanyWhere: the record a `note` kept, at `time`. A dictation cut off
/// before its text was recognized, or heard as nothing and without an
/// instruction, never began its post-processing: nobody got a request
/// (`failed_request`), so History's line "Sent" says nothing went. One cut
/// off later may have sent it, and its record says nothing of that: the
/// line says it isn't known.
///
/// Its recording may have gone to a server, for its text, its live words
/// or in pieces, which nothing kept (`RequestKind::Recording`): where a
/// server was in use when it ended (`DictationNote::server_in_use`), it may
/// have reached it; where the note can't tell (one from before that was
/// kept, or none that could be read), that isn't known. Only a note that
/// says no server was in use leaves the recording on this computer.
///
/// Whether its transcription ever ended is the note's word too
/// ([`DictationNote::not_transcribed`]); without it nothing says so.
fn record_of(note: &DictationNote, time: i64) -> Option<DictationRecord> {
    use danywhere_core::failed_request::{FailedRequest, Reached, RequestKind, ServerReached};
    let mut record = note.record.clone().unwrap_or_default();
    record.not_transcribed = note.not_transcribed;
    if note.server_in_use != Some(false) {
        record.failed_requests.push(FailedRequest {
            kind: RequestKind::Recording,
            server: note.server_in_use.map(|_| ServerReached {
                name: None,
                reached: Reached::Maybe,
                with_key: false,
            }),
            ..FailedRequest::new(time)
        });
    }
    // The word lists' check, which may have gone out.
    record.failed_requests.extend(note.word_check.clone());
    if note.post_process_requested && note.text.is_none() && note.instruction.is_none() {
        record.failed_requests.push(FailedRequest::new(time));
    }
    (!record.is_empty()).then_some(record)
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::events::testing::RecordingSink;
    use danywhere_core::history_entry::TranscribedWith;
    use danywhere_core::settings::RecordingStorageLimit;
    use std::path::Path;
    use std::sync::Arc;

    fn file(name: &str, modified: Option<i64>) -> RecordingFile {
        RecordingFile {
            name: name.to_string(),
            modified,
            empty: false,
        }
    }

    fn named(names: &[&str]) -> HashSet<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    const WRITTEN: i64 = 1_796_440_000;

    /// All of `files` were there when History opened.
    fn all(files: &[RecordingFile]) -> HashSet<String> {
        files.iter().map(|file| file.name.clone()).collect()
    }

    #[test]
    fn a_recording_no_entry_names_from_before_the_start_is_found_with_its_time() {
        let files = [
            file("handy-1796430000.opus", Some(WRITTEN - 5)),
            file("handy-1796420000.wav", None),
        ];
        assert_eq!(
            recordings_without_entry(&files, &named(&[]), &all(&files)),
            [
                ("handy-1796420000.wav".to_string(), 1_796_420_000),
                ("handy-1796430000.opus".to_string(), 1_796_430_000),
            ],
            "oldest first, at the time in their names"
        );
    }

    #[test]
    fn recordings_entries_name_and_files_that_are_no_recording_stay_alone() {
        let files = [
            file("handy-1796430000.opus", None),
            file("handy-1796430000-instruction.opus", None),
            file("handy-1796431000-instruction.opus", None),
            file("handy-1796432000.opus.partial", None),
            file(".DS_Store", Some(WRITTEN)),
            file("notes.txt", Some(WRITTEN)),
        ];
        assert_eq!(
            recordings_without_entry(
                &files,
                &named(&["handy-1796430000.opus", "handy-1796430000-instruction.opus"]),
                &all(&files)
            ),
            Vec::<(String, i64)>::new()
        );
    }

    #[test]
    fn a_numbered_recording_of_a_second_is_found_with_its_time_and_never_as_an_instruction() {
        let files = [
            file("handy-1796430000.opus", None),
            file("handy-1796430000-2.opus", None),
            file("handy-1796430000-3.wav", None),
            file("handy-1796430000-2-instruction.opus", None),
            file("handy-1796430000-2.opus.partial", None),
            file("handy-1796430000-2.opus.transcript.txt", None),
            file("handy-1796430000-instruction.opus", None),
        ];
        assert_eq!(
            recordings_without_entry(&files, &named(&["handy-1796430000.opus"]), &all(&files)),
            [
                ("handy-1796430000-2.opus".to_string(), 1_796_430_000),
                ("handy-1796430000-3.wav".to_string(), 1_796_430_000),
            ]
        );
    }

    #[test]
    fn an_empty_recording_is_no_recording_and_only_one_of_its_own_names_goes() {
        let empty = |name: &str, modified| RecordingFile {
            empty: true,
            ..file(name, modified)
        };
        let files = [
            empty("handy-1796430000.opus", None),
            empty("handy-1796430000-2.opus", None),
            empty("handy-1796430001.opus", None),
            empty("imported.opus", Some(WRITTEN)),
            empty("handy-1796430003.opus", None),
            file("handy-1796430002.opus", None),
        ];
        // The name a dictation of this start took a moment ago.
        let mut before = all(&files);
        before.remove("handy-1796430003.opus");
        let named = named(&["handy-1796430001.opus"]);
        assert_eq!(
            recordings_without_entry(&files, &named, &before),
            [("handy-1796430002.opus".to_string(), 1_796_430_002)]
        );
        assert_eq!(
            empty_names_left(&files, &named, &before),
            ["handy-1796430000.opus", "handy-1796430000-2.opus"]
        );
    }

    #[test]
    fn only_a_number_from_2_on_counts_in_a_name() {
        assert_eq!(time_in_name("handy-1796430000-2.opus"), Some(1_796_430_000));
        assert_eq!(
            time_in_name("handy-1796430000-12.opus"),
            Some(1_796_430_000)
        );
        assert_eq!(time_in_name("handy-1796430000.opus"), Some(1_796_430_000));
        for name in [
            "handy-1796430000-1.opus",
            "handy-1796430000-02.opus",
            "handy-1796430000-.opus",
            "handy-1796430000-x.opus",
            "handy-1796430000-2-3.opus",
            "handy-1796430000-instruction.opus",
            "handy-file-1796430000123.opus",
        ] {
            assert_eq!(time_in_name(name), None, "{name}");
        }
    }

    /// By what was there, not by its time: both are of one second.
    #[test]
    fn a_recording_of_this_start_is_left_to_its_dictation() {
        let files = [
            file("handy-1796430000.opus", None),
            file("handy-1796430000-2.opus", None),
        ];
        assert_eq!(
            recordings_without_entry(&files, &named(&[]), &named(&["handy-1796430000.opus"])),
            [("handy-1796430000.opus".to_string(), 1_796_430_000)]
        );
    }

    #[test]
    fn a_recording_without_a_time_in_its_name_goes_by_when_it_was_written() {
        let files = [
            file("imported.opus", Some(WRITTEN)),
            file("unknown.opus", None),
        ];
        assert_eq!(
            recordings_without_entry(&files, &named(&[]), &all(&files)),
            [("imported.opus".to_string(), WRITTEN)]
        );
    }

    fn open(dir: &Path) -> HistoryManager {
        HistoryManager::open(
            dir,
            Arc::new(RecordingSink::default()),
            Arc::new(RecordingStorageLimit::default),
        )
        .expect("open history")
    }

    fn tone(samples: usize) -> Vec<f32> {
        (0..samples)
            .map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / 16_000.0).sin() * 0.3)
            .collect()
    }

    /// A recording saved as a dictation's, `seconds_ago` before now.
    fn left_behind(history: &HistoryManager, seconds_ago: i64) -> String {
        let time = chrono::Utc::now().timestamp() - seconds_ago;
        let name = crate::recording::recording_file_name(&format!("handy-{time}"));
        crate::recording::save_recording(history.recordings_dir().join(&name), &tone(8_000))
            .expect("save the recording");
        name
    }

    fn files_in(history: &HistoryManager) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(history.recordings_dir())
            .expect("the recordings folder")
            .map(|entry| {
                entry
                    .expect("a file")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }

    #[test]
    fn the_next_start_gives_a_recording_left_behind_an_entry_to_transcribe_again() {
        let dir = tempfile::tempdir().expect("temp dir");
        let (kept, orphan) = {
            let history = open(dir.path());
            let kept = left_behind(&history, 600);
            history
                .save_entry(
                    kept.clone(),
                    "an earlier dictation".to_string(),
                    false,
                    None,
                    TranscribedWith::default(),
                )
                .expect("save the entry");
            // Cut off by a quit before its entry was saved.
            (kept, left_behind(&history, 300))
        };

        let history = open(dir.path());
        let made = history
            .keep_recordings_without_entry()
            .expect("keep the recordings");

        assert_eq!(made.len(), 1, "{made:?}");
        let entry = &made[0];
        assert_eq!(entry.file_name, orphan);
        assert_eq!(entry.transcription_text, "");
        assert!(!entry.recording_removed);
        let time: i64 = orphan
            .trim_start_matches("handy-")
            .trim_end_matches(".opus")
            .parse()
            .expect("the time in its name");
        assert_eq!(entry.timestamp, time, "at the time it was recorded");
        assert_eq!(
            HistoryManager::recording_samples_in(entry, history.recordings_dir())
                .expect("its recording plays")
                .len(),
            8_000
        );
        assert_eq!(files_in(&history), {
            let mut both = vec![kept, orphan];
            both.sort();
            both
        });

        assert!(
            history
                .keep_recordings_without_entry()
                .expect("again")
                .is_empty(),
            "an entry names it now"
        );
    }

    // DanyWhere: a dictation's transcript kept next to its recording until
    // its entry is saved (review finding 12), as a version before the note
    // kept it.

    #[test]
    fn the_next_start_gives_a_recording_left_behind_the_transcript_kept_with_it() {
        let dir = tempfile::tempdir().expect("temp dir");
        let orphan = {
            let history = open(dir.path());
            let orphan = left_behind(&history, 300);
            // Transcribed, then cut off by a quit while post-processed.
            history
                .keep_transcript(&orphan, "what was said")
                .expect("keep the transcript");
            orphan
        };

        let history = open(dir.path());
        let made = history
            .keep_recordings_without_entry()
            .expect("keep the recordings");

        assert_eq!(made.len(), 1, "{made:?}");
        assert_eq!(made[0].file_name, orphan);
        assert_eq!(made[0].transcription_text, "what was said");
        let stored = HistoryManager::entry_with_conn(
            &history.get_connection().expect("connection"),
            made[0].id,
        )
        .expect("read the entry");
        assert_eq!(stored.transcription_text, "what was said");
        assert_eq!(files_in(&history), [orphan], "the transcript went");
    }

    #[test]
    fn saving_the_entry_drops_the_transcript_kept_for_it() {
        let dir = tempfile::tempdir().expect("temp dir");
        let history = open(dir.path());
        let name = left_behind(&history, 5);
        history
            .keep_transcript(&name, "what was said")
            .expect("keep the transcript");
        history
            .save_entry(
                name.clone(),
                "what was said".to_string(),
                false,
                None,
                TranscribedWith::default(),
            )
            .expect("save the entry");
        assert_eq!(files_in(&history), [name]);
    }

    #[test]
    fn discarding_the_recording_drops_the_transcript_kept_for_it() {
        let dir = tempfile::tempdir().expect("temp dir");
        let history = open(dir.path());
        let name = left_behind(&history, 5);
        history
            .keep_transcript(&name, "what was said")
            .expect("keep the transcript");
        assert!(history.discard_recording(&name));
        assert_eq!(files_in(&history), Vec::<String>::new());
    }

    #[test]
    fn a_transcript_left_without_its_recording_goes_at_the_next_start() {
        let dir = tempfile::tempdir().expect("temp dir");
        {
            let history = open(dir.path());
            // Its recording couldn't be saved; the app quit before the entry.
            let time = chrono::Utc::now().timestamp() - 300;
            let name = crate::recording::recording_file_name(&format!("handy-{time}"));
            history
                .keep_transcript(&name, "what was said")
                .expect("keep the transcript");
        }
        let history = open(dir.path());
        assert!(history
            .keep_recordings_without_entry()
            .expect("keep the recordings")
            .is_empty());
        assert_eq!(files_in(&history), Vec::<String>::new());
    }

    #[test]
    fn a_new_database_adopts_no_recording() {
        let dir = tempfile::tempdir().expect("temp dir");
        let recordings = dir.path().join("recordings");
        std::fs::create_dir_all(&recordings).expect("the recordings folder");
        let time = chrono::Utc::now().timestamp() - 300;
        let name = crate::recording::recording_file_name(&format!("handy-{time}"));
        crate::recording::save_recording(recordings.join(&name), &tone(8_000))
            .expect("save the recording");

        let history = open(dir.path());
        assert!(history
            .keep_recordings_without_entry()
            .expect("keep the recordings")
            .is_empty());
        assert_eq!(files_in(&history), [name], "and deletes none");
    }

    /// The app ends and starts again within a second, as after a restart of
    /// its own; or the clock was set back meanwhile.
    #[test]
    fn a_start_in_the_second_the_app_ended_in_finds_its_recording_at_once() {
        for seconds_ago in [0, -1, -3600] {
            let dir = tempfile::tempdir().expect("temp dir");
            let (recording, finished) = {
                let history = open(dir.path());
                let recording = left_behind(&history, seconds_ago);
                history
                    .keep_note(&recording, &recorded_note())
                    .expect("keep the note");
                // A finished dictation of that second, all in its note.
                let finished = left_behind(&history, seconds_ago - 1);
                std::fs::remove_file(history.recordings_dir().join(&finished)).expect("remove");
                history
                    .keep_note(&finished, &finished_note(&finished))
                    .expect("keep the note");
                (recording, finished)
            };
            let history = open(dir.path());
            let made = history.keep_recordings_without_entry().expect("keep them");
            let mut names: Vec<_> = made.iter().map(|entry| entry.file_name.clone()).collect();
            names.sort();
            let mut expected = vec![recording.clone(), finished];
            expected.sort();
            assert_eq!(names, expected, "{seconds_ago} s ago");
            assert_eq!(files_in(&history), [recording], "{seconds_ago} s ago");
            drop(history);
            let again = open(dir.path());
            assert_eq!(again.keep_recordings_without_entry().expect("again"), []);
        }
    }

    /// Whatever the time in its name says, also after the clock was set
    /// back: the dictation that saved it since the start makes its entry.
    #[test]
    fn a_recording_saved_since_history_opened_is_left_to_its_dictation() {
        for seconds_ago in [0, -5, 1, 300] {
            let dir = tempfile::tempdir().expect("temp dir");
            drop(open(dir.path()));
            let history = open(dir.path());
            let name = left_behind(&history, seconds_ago);
            history
                .keep_note(&name, &recorded_note())
                .expect("keep the note");
            // The next dictation's name is taken, its audio not written yet.
            let taken = left_behind(&history, seconds_ago - 1);
            std::fs::write(history.recordings_dir().join(&taken), b"").expect("empty it");
            history
                .keep_note(&taken, &recorded_note())
                .expect("keep the note");
            let before = files_in(&history);
            assert!(history
                .keep_recordings_without_entry()
                .expect("keep the recordings")
                .is_empty());
            assert_eq!(files_in(&history), before, "{seconds_ago} s ago");
            history
                .save_entry(
                    name.clone(),
                    "what was said".to_string(),
                    false,
                    None,
                    TranscribedWith::default(),
                )
                .expect("its dictation saves its entry");
            assert_eq!(
                history.keep_recordings_without_entry().expect("again"),
                [],
                "{seconds_ago} s ago: never a second one"
            );
        }
    }

    // DanyWhere: the note kept beside a recording until its entry is saved
    // (`dictation_flow::in_progress`).

    use danywhere_core::dictation_flow::in_progress::{DictationNote, NoteWindow};
    use danywhere_core::dictation_record::{DictationRecord, RecordedEnd};
    use danywhere_core::failed_request::FailedRequest;
    use danywhere_core::history_versions::StepProfile;

    /// What a dictation's note holds once the recording ended: its profile
    /// and its end, and that post-processing was asked for.
    fn recorded_note() -> DictationNote {
        DictationNote {
            text: None,
            post_process_requested: true,
            record: Some(DictationRecord {
                profile: Some(StepProfile {
                    id: "profile_1795300000001".to_string(),
                    name: "Mail".to_string(),
                }),
                end: Some(RecordedEnd {
                    id: "end_1795307930035".to_string(),
                    name: "Send".to_string(),
                    shortcut: "ctrl+enter".to_string(),
                    prompt_id: String::new(),
                    ended_through: None,
                }),
                post_process_failure: None,
                delivered: None,
                failed_requests: Vec::new(),
                server_needed: None,
                failed_step: None,
                not_transcribed: false,
            }),
            window: None,
            instruction: None,
            server_in_use: Some(false),
            ..Default::default()
        }
    }

    fn with_window(note: DictationNote) -> DictationNote {
        DictationNote {
            window: Some(NoteWindow {
                app_id: "com.apple.mail".to_string(),
                app_name: "Mail".to_string(),
                title: Some("Re: Angebot".to_string()),
            }),
            ..note
        }
    }

    /// A recording left behind with `note` beside it, as the dictation flow
    /// leaves it when the app ends at that point; then the next start.
    fn started_after(
        note: Option<&DictationNote>,
    ) -> (tempfile::TempDir, String, Vec<HistoryEntry>) {
        let dir = tempfile::tempdir().expect("temp dir");
        let orphan = {
            let history = open(dir.path());
            let orphan = left_behind(&history, 300);
            if let Some(note) = note {
                history.keep_note(&orphan, note).expect("keep the note");
            }
            orphan
        };
        let history = open(dir.path());
        let made = history
            .keep_recordings_without_entry()
            .expect("keep the recordings");
        (dir, orphan, made)
    }

    fn stored(dir: &Path, id: i64) -> HistoryEntry {
        let history = open(dir);
        HistoryManager::entry_with_conn(&history.get_connection().expect("connection"), id)
            .expect("read the entry")
    }

    #[test]
    fn a_dictation_cut_off_at_each_stage_gets_one_entry_with_all_that_was_known() {
        let recorded = recorded_note();
        let recognized = DictationNote {
            text: Some("Danke für das Angebot".to_string()),
            ..recorded.clone()
        };
        let in_window = with_window(recognized.clone());
        let with_instruction = DictationNote {
            instruction: Some("mach es förmlicher".to_string()),
            ..in_window.clone()
        };
        for (stage, note) in [
            ("recorded", &recorded),
            ("recognized", &recognized),
            ("in its window", &in_window),
            ("with its instruction", &with_instruction),
        ] {
            let (dir, orphan, made) = started_after(Some(note));
            assert_eq!(made.len(), 1, "{stage}: {made:?}");
            let entry = stored(dir.path(), made[0].id);
            assert_eq!(made[0], entry, "{stage}: as stored");
            assert_eq!(entry.file_name, orphan, "{stage}");
            assert!(!entry.recording_removed, "{stage}");
            assert_eq!(
                entry.transcription_text,
                note.text.clone().unwrap_or_default(),
                "{stage}"
            );
            assert!(entry.post_process_requested, "{stage}");
            // A dictation cut off before it was recognized, or heard as
            // nothing without an instruction, never began its
            // post-processing: its record says nobody got a request. One
            // cut off later may have sent it, and says nothing of it.
            let expected = if note.text.is_none() && note.instruction.is_none() {
                note.record.clone().map(|record| DictationRecord {
                    failed_requests: vec![FailedRequest::new(entry.timestamp)],
                    ..record
                })
            } else {
                note.record.clone()
            };
            assert_eq!(entry.dictation, expected, "{stage}");
            assert_eq!(
                (
                    entry.window_context.window_app_id.clone(),
                    entry.window_context.window_app_name.clone(),
                    entry.window_context.window_title.clone(),
                ),
                match &note.window {
                    Some(window) => (
                        Some(window.app_id.clone()),
                        Some(window.app_name.clone()),
                        window.title.clone()
                    ),
                    None => (None, None, None),
                },
                "{stage}"
            );
            assert_eq!(entry.spoken_instruction, note.instruction, "{stage}");
            assert_eq!(entry.spoken_instruction_file, None, "{stage}");
            assert_eq!(entry.post_processed_text, None, "{stage}");
            let time: i64 = orphan
                .trim_start_matches("handy-")
                .trim_end_matches(".opus")
                .parse()
                .expect("the time in its name");
            assert_eq!(
                entry.timestamp, time,
                "{stage}: at the time it was recorded"
            );

            let history = open(dir.path());
            assert_eq!(
                files_in(&history),
                std::slice::from_ref(&orphan),
                "{stage}: the note went"
            );
            assert!(
                history
                    .keep_recordings_without_entry()
                    .expect("again")
                    .is_empty(),
                "{stage}: a second start makes no second entry"
            );
        }
    }

    /// Whether the entry a start makes from `note` counts as never
    /// transcribed, as stored.
    fn never_transcribed(note: Option<&DictationNote>) -> bool {
        let (dir, _orphan, made) = started_after(note);
        let entry = stored(dir.path(), made[0].id);
        assert_eq!(made[0], entry, "told as stored");
        entry.dictation.is_some_and(|record| record.not_transcribed)
    }

    /// The app ended during the recording, or before its transcription had
    /// ended: nobody tried and failed, and the entry says so.
    #[test]
    fn a_recording_whose_transcription_never_ended_gets_an_entry_that_says_so() {
        let settings = danywhere_core::settings::get_default_settings();
        assert!(never_transcribed(Some(&DictationNote::of_cut_short(
            &settings
        ))));
        assert!(never_transcribed(Some(&DictationNote {
            not_transcribed: true,
            ..recorded_note()
        })));
    }

    /// Nothing is guessed: one transcribed (heard as nothing here), one
    /// whose note is from before that was kept, and one without a note.
    #[test]
    fn a_recording_whose_note_doesnt_say_it_isnt_called_never_transcribed() {
        assert!(!never_transcribed(Some(&recorded_note())));
        let from_before: DictationNote =
            serde_json::from_str(r#"{"post_process_requested":false,"server_in_use":true}"#)
                .expect("a note of 0.11.1");
        assert!(!never_transcribed(Some(&from_before)));
        assert!(!never_transcribed(None));
        // A failed one's entry is in the note, and has the word.
        let mut failed = finished_note("handy-1796500000.opus");
        failed.not_transcribed = true;
        assert!(!never_transcribed(Some(&failed)));
    }

    #[test]
    fn a_recording_cut_off_while_a_server_was_in_use_may_have_reached_it() {
        use danywhere_core::failed_request::{Reached, RequestKind};
        // With a text and without post-processing, and before its text:
        // a server in use may have got the recording either way, for its
        // text, its live words or its pieces.
        for note in [
            DictationNote {
                text: Some("Danke für das Angebot".to_string()),
                post_process_requested: false,
                server_in_use: Some(true),
                ..recorded_note()
            },
            DictationNote {
                server_in_use: Some(true),
                ..recorded_note()
            },
        ] {
            let (_dir, _orphan, made) = started_after(Some(&note));
            let requests = made[0]
                .dictation
                .as_ref()
                .map(|record| record.failed_requests.clone())
                .unwrap_or_default();
            let recording: Vec<_> = requests
                .iter()
                .filter(|request| request.kind == RequestKind::Recording)
                .collect();
            assert_eq!(recording.len(), 1, "{note:?}: {requests:?}");
            assert_eq!(
                recording[0].server.as_ref().map(|server| server.reached),
                Some(Reached::Maybe),
                "{note:?}"
            );
            assert!(recording[0].left_this_computer(), "{note:?}");
        }
    }

    #[test]
    fn a_recording_whose_note_cant_tell_or_is_missing_says_that_it_isnt_known() {
        use danywhere_core::failed_request::RequestKind;
        let from_before = DictationNote {
            text: Some("Danke".to_string()),
            post_process_requested: false,
            server_in_use: None,
            ..recorded_note()
        };
        for note in [Some(&from_before), None] {
            let (_dir, _orphan, made) = started_after(note);
            let requests = made[0]
                .dictation
                .as_ref()
                .map(|record| record.failed_requests.clone())
                .unwrap_or_default();
            assert_eq!(
                requests
                    .iter()
                    .map(|request| (request.kind, request.server.is_none()))
                    .collect::<Vec<_>>(),
                [(RequestKind::Recording, true)],
                "{note:?}: a recording whose way nobody knows"
            );
        }
    }

    #[test]
    fn a_recording_made_without_a_server_says_nothing_went() {
        let note = DictationNote {
            text: Some("Danke".to_string()),
            post_process_requested: false,
            ..recorded_note()
        };
        let (_dir, _orphan, made) = started_after(Some(&note));
        assert_eq!(
            made[0]
                .dictation
                .as_ref()
                .map(|record| record.failed_requests.len()),
            Some(0)
        );
    }

    #[test]
    fn a_note_that_cant_be_read_counts_as_none_and_the_log_doesnt_quote_it() {
        log_lines::start();
        let dir = tempfile::tempdir().expect("temp dir");
        let orphan = {
            let history = open(dir.path());
            let orphan = left_behind(&history, 300);
            for (i, broken) in [
                r#"{"text": 987654321, "post_process_requested": "Geheimtext"}"#,
                r#"{"text": "Geheimtext 987654321""#,
            ]
            .iter()
            .enumerate()
            {
                std::fs::write(
                    history.recordings_dir().join(note_file_name(&orphan)),
                    broken,
                )
                .expect("write");
                assert_eq!(history.read_note(&orphan), None, "{i}");
            }
            orphan
        };
        let history = open(dir.path());
        let made = history
            .keep_recordings_without_entry()
            .expect("keep the recordings");
        assert_eq!(made.len(), 1, "the recording still gets its entry");
        assert_eq!(made[0].file_name, orphan);
        assert_eq!(made[0].transcription_text, "");
        // Nothing of it is known, also not whether its recording left.
        assert_eq!(
            made[0].dictation.as_ref().map(|record| record
                .failed_requests
                .iter()
                .map(|request| (request.kind, request.server.is_none()))
                .collect::<Vec<_>>()),
            Some(vec![(
                danywhere_core::failed_request::RequestKind::Recording,
                true
            )])
        );
        assert_eq!(files_in(&history), [orphan]);
        assert_eq!(log_lines::holding("Geheimtext"), Vec::<String>::new());
        assert_eq!(log_lines::holding("987654321"), Vec::<String>::new());
        assert!(
            !log_lines::holding("can't be read").is_empty(),
            "a warning says so"
        );
    }

    #[test]
    fn a_note_left_without_its_recording_goes_at_the_next_start() {
        let dir = tempfile::tempdir().expect("temp dir");
        {
            let history = open(dir.path());
            let time = chrono::Utc::now().timestamp() - 300;
            let name = crate::recording::recording_file_name(&format!("handy-{time}"));
            history
                .keep_note(&name, &recorded_note())
                .expect("keep the note");
        }
        let history = open(dir.path());
        assert!(history
            .keep_recordings_without_entry()
            .expect("keep the recordings")
            .is_empty());
        assert_eq!(files_in(&history), Vec::<String>::new());
    }

    #[test]
    fn the_recordings_save_writes_the_note_and_the_entry_or_a_discard_drops_it() {
        let dir = tempfile::tempdir().expect("temp dir");
        let history = open(dir.path());
        let note = recorded_note();
        let save = |history: &HistoryManager| {
            let (name, saving) = crate::dictation_history::save_recording_with_note(
                history.recordings_dir(),
                tone(8_000),
                note.clone(),
            );
            let saved = danywhere_core::runtime::block_on(saving).expect("the save runs");
            assert!(saved.is_ok());
            name
        };
        let kept = save(&history);
        assert_eq!(history.read_note(&kept), Some(note.clone()));
        history
            .save_entry(
                kept.clone(),
                "what was said".to_string(),
                false,
                None,
                TranscribedWith::default(),
            )
            .expect("save the entry");
        assert_eq!(history.read_note(&kept), None);
        assert_eq!(files_in(&history), std::slice::from_ref(&kept));

        let cancelled = save(&history);
        assert_eq!(history.read_note(&cancelled), Some(note));
        // The audio of its instruction, written while its entry waited.
        let audio = spoken_instruction_file_name(&cancelled);
        std::fs::write(history.recordings_dir().join(audio), b"its audio").expect("write");
        assert!(history.discard_recording(&cancelled));
        assert_eq!(files_in(&history), [kept]);
    }

    /// Has every new entry of `history` refused, as a full disk or a
    /// database another program holds refuses it.
    fn refuse_entries(history: &HistoryManager) {
        history
            .connection_for_a_test()
            .expect("connection")
            .execute_batch(
                "CREATE TRIGGER refused BEFORE INSERT ON transcription_history BEGIN
                     SELECT RAISE(ABORT, 'refused by the test');
                 END;",
            )
            .expect("the trigger");
    }

    /// Takes the refusal of [`refuse_entries`] back.
    fn take_entries_again(dir: &Path) {
        rusqlite::Connection::open(dir.join("history.db"))
            .expect("open the database")
            .execute_batch("DROP TRIGGER IF EXISTS refused; DROP TRIGGER IF EXISTS refused_record;")
            .expect("drop the triggers");
    }

    /// Saves a post-processed dictation whose recording is `name`, with all
    /// its entry keeps.
    fn save_post_processed(history: &HistoryManager, name: &str) -> Result<HistoryEntry> {
        use danywhere_core::history_entry::SpokenInstruction;
        use danywhere_core::history_versions::{
            AiStepDetails, PostProcessed, ServerPart, StepPrompt, StepServer,
        };
        use danywhere_core::language_decision::{LanguageDecision, LanguageSource};
        history.save_entry_with_record(
            name.to_string(),
            "danke für das angebot".to_string(),
            true,
            Some(PostProcessed {
                text: "Vielen Dank für Ihr Angebot.".to_string(),
                prompt: Some("Mach es förmlich.".to_string()),
                prompt_name: Some("Förmlich".to_string()),
                spoken_instruction: true,
                details: AiStepDetails {
                    prompts: vec![StepPrompt {
                        name: "Förmlich".to_string(),
                        text: "Mach es förmlich.".to_string(),
                    }],
                    provider: Some("openai".to_string()),
                    model: Some("a-language-model".to_string()),
                    instruction: Some("mach es kürzer".to_string()),
                    took_ms: Some(1_200),
                    ..Default::default()
                },
            }),
            TranscribedWith {
                language: Some(LanguageDecision {
                    language: Some("de".to_string()),
                    source: LanguageSource::Detected,
                }),
                model: Some("whisper-large-v3-turbo".to_string()),
                server: Some(StepServer {
                    name: Some("Server".to_string()),
                    part: ServerPart::Ran,
                    sent: true,
                    with_key: false,
                    unsure: false,
                }),
            },
            Some(SpokenInstruction {
                text: "mach es kürzer".to_string(),
                samples: Vec::new(),
            }),
            recorded_note().record,
        )
    }

    /// `entry` without what differs between two entries of the same
    /// dictation: its number, its recording's name and its time.
    fn alike(entry: &HistoryEntry) -> HistoryEntry {
        let mut entry = entry.clone();
        entry.id = 0;
        entry.file_name = String::new();
        entry.timestamp = 0;
        entry.title = String::new();
        for step in entry.versions.iter_mut().flat_map(|v| v.steps.iter_mut()) {
            step.at = None;
        }
        entry
    }

    /// The entry a dictation gets where saving it works.
    fn as_saved() -> HistoryEntry {
        let dir = tempfile::tempdir().expect("temp dir");
        let history = open(dir.path());
        let name = left_behind(&history, 5);
        let entry = save_post_processed(&history, &name).expect("save the entry");
        drop(history);
        stored(dir.path(), entry.id)
    }

    #[test]
    fn a_dictation_whose_entry_could_not_be_saved_gets_all_of_it_at_the_next_start() {
        let dir = tempfile::tempdir().expect("temp dir");
        let name = {
            let history = open(dir.path());
            let name = left_behind(&history, 300);
            let note = with_window(DictationNote {
                text: Some("danke für das angebot".to_string()),
                instruction: Some("mach es kürzer".to_string()),
                server_in_use: Some(true),
                ..recorded_note()
            });
            history.keep_note(&name, &note).expect("keep the note");
            refuse_entries(&history);
            save_post_processed(&history, &name).expect_err("the entry is refused");
            name
        };
        take_entries_again(dir.path());
        let made = open(dir.path())
            .keep_recordings_without_entry()
            .expect("keep the recordings");
        assert_eq!(made.len(), 1, "{made:?}");
        let entry = stored(dir.path(), made[0].id);
        assert_eq!(made[0], entry, "as stored");
        assert_eq!(entry.file_name, name);
        assert_eq!(
            entry.window_context.window_app_id.as_deref(),
            Some("com.apple.mail"),
            "and its window, as the note has it"
        );
        let entry = HistoryEntry {
            window_context: Default::default(),
            ..entry
        };
        assert_eq!(alike(&entry), alike(&as_saved()));
        assert_eq!(files_in(&open(dir.path())), [name], "the note went");
    }

    /// The row and what it keeps of its dictation are one write: an entry
    /// told as not saved isn't there in half, which the next start would
    /// take for the whole.
    #[test]
    fn an_entry_is_saved_with_its_record_or_not_at_all() {
        let dir = tempfile::tempdir().expect("temp dir");
        {
            let history = open(dir.path());
            let name = left_behind(&history, 300);
            history
                .connection_for_a_test()
                .expect("connection")
                .execute_batch(
                    "CREATE TRIGGER refused_record BEFORE UPDATE ON transcription_history BEGIN
                         SELECT RAISE(ABORT, 'refused by the test');
                     END;",
                )
                .expect("the trigger");
            save_post_processed(&history, &name).expect_err("the record is refused");
        }
        take_entries_again(dir.path());
        let made = open(dir.path())
            .keep_recordings_without_entry()
            .expect("keep the recordings");
        assert_eq!(made.len(), 1, "no half of it was there: {made:?}");
        assert_eq!(alike(&made[0]), alike(&as_saved()));
    }

    #[test]
    fn a_note_whose_unsaved_entry_cant_be_read_still_gives_the_rest() {
        let dir = tempfile::tempdir().expect("temp dir");
        {
            let history = open(dir.path());
            let name = left_behind(&history, 300);
            // As a later version might write it.
            let note = r#"{"text":"what was said","post_process_requested":false,
                "server_in_use":false,"unsaved":{"id":"another form"}}"#;
            std::fs::write(history.recordings_dir().join(note_file_name(&name)), note)
                .expect("write the note");
        }
        let made = open(dir.path())
            .keep_recordings_without_entry()
            .expect("keep the recordings");
        assert_eq!(made.len(), 1);
        assert_eq!(made[0].transcription_text, "what was said");
    }

    /// The note of a finished dictation, as it goes beside its recording
    /// `name` before its text goes in (`dictation_flow::saving`): its
    /// entry, with its window, its context and how its text went, and the
    /// pieces.
    fn finished_note(name: &str) -> DictationNote {
        use danywhere_core::dictation_context::{
            EntryContextOutcome, EntryWindowContext, WordReplacement,
        };
        use danywhere_core::dictation_record::{DeliveryWay, RecordedDelivery};
        use danywhere_core::history_entry::{
            of_dictation, EntryTextPiece, EntryTextPieces, NewDictation,
        };
        let mut entry = of_dictation(
            NewDictation {
                file_name: name.to_string(),
                transcription_text: "danke für das angebot".to_string(),
                spoken_instruction: Some("mach es kürzer".to_string()),
                record: Some(DictationRecord {
                    delivered: Some(RecordedDelivery {
                        way: DeliveryWay::Pasted,
                        paste_method: None,
                        app_name: Some("Mail".to_string()),
                        text: "danke für das angebot".to_string(),
                        append_text: String::new(),
                        at: 1_796_500_000,
                    }),
                    ..recorded_note().record.expect("a record")
                }),
                ..Default::default()
            },
            1_796_500_000,
        );
        entry.window_context = EntryWindowContext {
            window_app_id: Some("com.apple.mail".to_string()),
            window_app_name: Some("Mail".to_string()),
            window_title: Some("Angebot".to_string()),
            context_requested: true,
            word_replacements: vec![WordReplacement {
                original: "Angabe".to_string(),
                replacement: "Angebot".to_string(),
            }],
            context_outcome: Some(EntryContextOutcome::NoApp),
            ..Default::default()
        };
        DictationNote {
            unsaved: Some(Box::new(entry)),
            pieces: vec![danywhere_core::collected_context::ContextPiece {
                text: "a piece of the context".to_string(),
                app: Some("Safari".to_string()),
            }],
            text_pieces: Some(EntryTextPieces {
                pieces: vec![EntryTextPiece {
                    text: "a piece of the text".to_string(),
                    taken_at_ms: 5,
                    piece_id: Some("piece".to_string()),
                    ..Default::default()
                }],
                spoken_from_ms: 7,
                after: Some(danywhere_core::workflow::After::Removed),
                ..Default::default()
            }),
            ..recorded_note()
        }
    }

    /// `entry` as History gives it back, but for its number, its title and
    /// what the window shows of its pieces.
    fn as_made(entry: &HistoryEntry) -> HistoryEntry {
        HistoryEntry {
            id: 0,
            title: String::new(),
            text_parts: Vec::new(),
            ..entry.clone()
        }
    }

    /// The app ended after the text went in and before its entry was
    /// saved: the next start saves the entry with all that belongs to it,
    /// once.
    #[test]
    fn a_finished_dictation_gets_its_entry_with_all_it_had_at_the_next_start() {
        let dir = tempfile::tempdir().expect("temp dir");
        let (name, note, audio) = {
            let history = open(dir.path());
            let name = left_behind(&history, 300);
            let note = finished_note(&name);
            history.keep_note(&name, &note).expect("keep the note");
            // Written before the entry's save.
            let audio = spoken_instruction_file_name(&name);
            std::fs::write(history.recordings_dir().join(&audio), b"its audio").expect("write");
            (name, note, audio)
        };
        let history = open(dir.path());
        let made = history.keep_recordings_without_entry().expect("keep them");
        assert_eq!(made.len(), 1, "{made:?}");
        let id = made[0].id;
        let expected = HistoryEntry {
            spoken_instruction_file: Some(audio.clone()),
            ..*note.unsaved.clone().expect("the entry")
        };
        assert_eq!(as_made(&stored(dir.path(), id)), expected);
        assert_eq!(history.entry_pieces(id).expect("read"), note.pieces);
        assert_eq!(
            Some(history.entry_text_pieces(id).expect("read")),
            note.text_pieces
        );
        let mut left = files_in(&history);
        left.sort();
        let mut there = [name, audio];
        there.sort();
        assert_eq!(left, there, "the note went");
        // Another start finds nothing more to do.
        let again = open(dir.path());
        assert_eq!(again.keep_recordings_without_entry().expect("again"), []);
    }

    /// The entry was saved, and the app ended before its note was gone, or
    /// the note was written again that very moment: no second entry.
    #[test]
    fn a_note_beside_an_entry_already_saved_makes_no_second_one() {
        let dir = tempfile::tempdir().expect("temp dir");
        let name = {
            let history = open(dir.path());
            let name = left_behind(&history, 300);
            let note = finished_note(&name);
            let entry = *note.unsaved.clone().expect("the entry");
            let new = NewEntry::alone(&entry);
            history.save_new_entry(new).expect("save").expect("saved");
            history.keep_note(&name, &note).expect("the note");
            name
        };
        let history = open(dir.path());
        assert_eq!(history.keep_recordings_without_entry().expect("none"), []);
        assert_eq!(files_in(&history), [name], "the note went");
    }

    /// Its recording couldn't be saved either: its note alone gives its
    /// entry, which says that it has none.
    #[test]
    fn a_finished_dictation_without_its_recording_gets_its_entry_from_the_note() {
        // Nothing was written, or only the name was taken.
        for empty_file in [false, true] {
            let dir = tempfile::tempdir().expect("temp dir");
            {
                let history = open(dir.path());
                let name = left_behind(&history, 300);
                let recording = history.recordings_dir().join(&name);
                std::fs::remove_file(&recording).expect("remove");
                if empty_file {
                    std::fs::write(&recording, b"").expect("write");
                }
                let mut note = finished_note(&name);
                let entry = note.unsaved.as_mut().expect("the entry");
                entry.recording_not_saved = true;
                entry.recording_removed = true;
                history.keep_note(&name, &note).expect("the note");
            }
            let history = open(dir.path());
            let made = history.keep_recordings_without_entry().expect("keep it");
            assert_eq!(made.len(), 1, "{empty_file}: {made:?}");
            assert_eq!(made[0].transcription_text, "danke für das angebot");
            assert!(made[0].recording_not_saved && made[0].recording_removed);
            assert_eq!(files_in(&history), Vec::<String>::new(), "{empty_file}");
            let again = open(dir.path());
            assert_eq!(again.keep_recordings_without_entry().expect("again"), []);
        }
    }

    /// A note without an entry says of no recording that isn't there: as
    /// before, it goes.
    #[test]
    fn a_note_without_an_entry_and_without_a_recording_goes() {
        let dir = tempfile::tempdir().expect("temp dir");
        {
            let history = open(dir.path());
            let name = left_behind(&history, 300);
            std::fs::remove_file(history.recordings_dir().join(&name)).expect("remove");
            history.keep_note(&name, &recorded_note()).expect("a note");
        }
        let history = open(dir.path());
        assert_eq!(history.keep_recordings_without_entry().expect("none"), []);
        assert_eq!(files_in(&history), Vec::<String>::new());
    }

    /// The start's save fails once more (a full disk, a database somebody
    /// holds), and there is no recording either: the note is all there is
    /// of the dictation, so it stays until a start saves its entry.
    #[test]
    fn a_note_whose_entry_is_refused_again_stays_until_it_is_saved() {
        let dir = tempfile::tempdir().expect("temp dir");
        let note = {
            let history = open(dir.path());
            let name = left_behind(&history, 300);
            std::fs::remove_file(history.recordings_dir().join(&name)).expect("remove");
            let note = finished_note(&name);
            history.keep_note(&name, &note).expect("the note");
            refuse_entries(&history);
            note_file_name(&name)
        };
        for start in ["the first", "the second"] {
            let history = open(dir.path());
            assert_eq!(history.keep_recordings_without_entry().expect(start), []);
            assert_eq!(files_in(&history), std::slice::from_ref(&note), "{start}");
        }
        take_entries_again(dir.path());
        let history = open(dir.path());
        let made = history.keep_recordings_without_entry().expect("keep it");
        assert_eq!(made.len(), 1, "{made:?}");
        assert_eq!(made[0].transcription_text, "danke für das angebot");
        assert_eq!(files_in(&history), Vec::<String>::new());
        let again = open(dir.path());
        assert_eq!(again.keep_recordings_without_entry().expect("again"), []);
    }

    /// What History keeps beside an entry goes in with it or, where the
    /// database refuses that part alone, is left out: the entry is worth
    /// more, and no later start would do better.
    #[test]
    fn a_part_the_database_refuses_costs_that_part_alone() {
        let dir = tempfile::tempdir().expect("temp dir");
        let history = open(dir.path());
        history
            .connection_for_a_test()
            .expect("connection")
            .execute_batch(
                "CREATE TRIGGER refused_piece BEFORE INSERT ON entry_context_pieces BEGIN
                     SELECT RAISE(ABORT, 'refused by the test');
                 END;",
            )
            .expect("the trigger");
        let name = left_behind(&history, 0);
        let note = finished_note(&name);
        let entry = note.unsaved.as_deref().expect("the entry");
        let saved = history
            .save_new_entry(NewEntry {
                pieces: &note.pieces,
                text_pieces: note.text_pieces.as_ref(),
                ..NewEntry::alone(entry)
            })
            .expect("save")
            .expect("saved");
        assert_eq!(as_made(&stored(dir.path(), saved.id)), *entry);
        assert_eq!(history.entry_pieces(saved.id).expect("read"), []);
        assert_eq!(
            Some(history.entry_text_pieces(saved.id).expect("read")),
            note.text_pieces
        );
    }

    /// A note without a recording whose content can't be read may hold a
    /// whole entry: it stays.
    #[test]
    fn a_note_without_a_recording_that_cant_be_understood_stays() {
        // Cut off, and with an entry in a form this version doesn't know.
        for content in ["{", r#"{"text":"hello","unsaved":{"in":"another form"}}"#] {
            let dir = tempfile::tempdir().expect("temp dir");
            let note = {
                let history = open(dir.path());
                let name = left_behind(&history, 300);
                std::fs::remove_file(history.recordings_dir().join(&name)).expect("remove");
                let note = note_file_name(&name);
                std::fs::write(history.recordings_dir().join(&note), content).expect("write");
                note
            };
            let history = open(dir.path());
            assert_eq!(history.keep_recordings_without_entry().expect("none"), []);
            assert_eq!(files_in(&history), [note], "{content}");
        }
    }

    /// The note's file can't be read at this start (another program holds
    /// it): its recording waits with it, and the start that can read it
    /// makes the entry with all the note says.
    #[test]
    fn a_recording_whose_note_cant_be_read_now_waits_for_the_next_start() {
        let dir = tempfile::tempdir().expect("temp dir");
        let (name, note) = {
            let history = open(dir.path());
            let name = left_behind(&history, 300);
            let note = finished_note(&name);
            (name, note)
        };
        // Reading a folder as a file fails on every system.
        let file = dir.path().join("recordings").join(note_file_name(&name));
        std::fs::create_dir(&file).expect("a folder in the note's place");
        {
            let history = open(dir.path());
            assert_eq!(history.keep_recordings_without_entry().expect("none"), []);
        }
        std::fs::remove_dir(&file).expect("the folder goes");
        let history = open(dir.path());
        history.keep_note(&name, &note).expect("the note");
        let made = history.keep_recordings_without_entry().expect("keep it");
        assert_eq!(made.len(), 1, "{made:?}");
        assert_eq!(made[0].transcription_text, "danke für das angebot");
        assert_eq!(files_in(&history), [name]);
    }

    /// The lines of the log that hold `marker`, from every test of the
    /// crate (`crate::log_capture`).
    mod log_lines {
        pub use crate::log_capture::start;

        pub fn holding(marker: &str) -> Vec<String> {
            crate::log_capture::lines()
                .into_iter()
                .filter(|line| line.contains(marker))
                .collect()
        }
    }
}
