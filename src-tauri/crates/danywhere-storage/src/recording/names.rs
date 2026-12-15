//! DanyWhere: the names of History's recordings. A dictation's recording is
//! named after the second it was stopped, `handy-<Unix seconds>.opus`; a
//! further recording of that second gets a number, `handy-<seconds>-2.opus`,
//! then `-3`, so that no two dictations share a file. Everything kept
//! beside a recording is named after it: the audio of its spoken
//! instruction ([`spoken_instruction_file_name`]), the note kept until its
//! entry is saved ([`note_file_name`], and a version before's transcript,
//! [`transcript_file_name`]) and what is written
//! aside first (`.partial`).

use std::fs::OpenOptions;
use std::io::ErrorKind;
use std::path::Path;

use crate::history::spoken_instruction_file_name;
use crate::recording::recording_file_name;
use crate::recordings_without_entry::{note_file_name, transcript_file_name};

/// A name [`take_recording_name`] couldn't take: `name` is the one it
/// tried, which nothing in the folder belonged to when it looked, and
/// `error` why its file couldn't be created.
#[derive(Debug)]
pub struct NameNotTaken {
    pub name: String,
    pub error: std::io::Error,
}

/// Takes the name of a new recording with the stem `stem` (`handy-<seconds>`)
/// in `recordings_dir`: the stem's own name when nothing belongs to it,
/// else the first free one of `<stem>-2`, `<stem>-3`, … A name is free when
/// no file of it is there ([`files_of`]); it is taken by creating its file,
/// empty, which succeeds once only (`create_new`), so two threads that take
/// a name at the same moment get two. The recording is then written over
/// that file.
pub fn take_recording_name(recordings_dir: &Path, stem: &str) -> Result<String, NameNotTaken> {
    // Ends: each number passed over has a file in the folder.
    for number in 1u64.. {
        let candidate = numbered(stem, number);
        let in_use = files_of(&candidate)
            .iter()
            .any(|file| std::fs::symlink_metadata(recordings_dir.join(file)).is_ok());
        if in_use {
            continue;
        }
        let name = recording_file_name(&candidate);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(recordings_dir.join(&name))
        {
            Ok(_) => return Ok(name),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(NameNotTaken { name, error }),
        }
    }
    unreachable!("a folder holds fewer files than there are numbers")
}

/// `stem` with `number`: the first one without.
fn numbered(stem: &str, number: u64) -> String {
    if number == 1 {
        stem.to_string()
    } else {
        format!("{stem}-{number}")
    }
}

/// Every file that belongs to a recording with the stem `stem`: the
/// recording in either format, its note and the transcript a version
/// before kept, the audio of its spoken
/// instruction, and each of them written aside.
fn files_of(stem: &str) -> Vec<String> {
    let opus = recording_file_name(stem);
    let wav = format!("{stem}.wav");
    let mut files = Vec::with_capacity(16);
    for recording in [opus.clone(), wav] {
        files.push(transcript_file_name(&recording));
        files.push(note_file_name(&recording));
        files.push(recording);
    }
    files.push(spoken_instruction_file_name(&opus));
    let partials: Vec<String> = files.iter().map(|file| format!("{file}.partial")).collect();
    files.extend(partials);
    files
}

/// The second a recording's name holds: `handy-<seconds>.opus`, or with a
/// number, `handy-<seconds>-<n>.opus` (`n` from 2 on, as
/// [`take_recording_name`] gives it); `None` for any other name, among them
/// the audio of a spoken instruction.
pub fn time_in_name(name: &str) -> Option<i64> {
    let rest = Path::new(name)
        .file_stem()?
        .to_str()?
        .strip_prefix("handy-")?;
    let seconds = match rest.split_once('-') {
        None => rest,
        Some((seconds, number)) => {
            let counted = !number.starts_with('0')
                && number.bytes().all(|b| b.is_ascii_digit())
                && number.parse::<u64>().is_ok_and(|n| n >= 2);
            if !counted {
                return None;
            }
            seconds
        }
    };
    if seconds.is_empty() || !seconds.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    seconds.parse().ok()
}

#[cfg(test)]
mod tests;
