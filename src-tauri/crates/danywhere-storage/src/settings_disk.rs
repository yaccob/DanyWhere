//! The settings file on disk (`settings_store.json`): a
//! [`SettingsFile`] of the core that reads the file once, keeps what it
//! holds in memory and writes every change back shortly after, off the
//! caller's thread.
//!
//! The file is a JSON object whose key `settings` holds the settings, as
//! the store plugin wrote it up to 0.9.0; other keys are kept as found.
//! What this module adds to the plugin's way is that the settings never go
//! missing without a word:
//!
//! - **A write never touches the file in place.** The new contents go into
//!   a temporary file beside it, are flushed to the disk and renamed over
//!   it, so that a crash, a power cut or a full disk leaves the old file
//!   whole. A write that fails is reported ([`SettingsDisk::on_save`]).
//! - **A file no settings can be read from is never overwritten.** It is
//!   moved aside under a name with the time in it
//!   (`settings_store.unreadable-20261205-041500.json`) and stays there
//!   until the user removes it. If it can't be moved, nothing is written
//!   for the rest of the run ([`Opened::Blocked`]).
//! - **Backups** in the folder `settings-backups` beside the file: of what
//!   a run finds when it opens the file, of what it leaves when it ends
//!   ([`SettingsDisk::finish`]), and during a long run of what is on disk
//!   once a day. The same state is kept once. The three newest stay, and
//!   of the older ones the last of each day, ten at most ([`kept`]). When
//!   the file is unreadable, the newest readable backup becomes the file
//!   again ([`Opened::Restored`]).
//!
//! The file and its backups hold API keys: they are created readable by
//! the user only, and nothing here logs their contents.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use chrono::{NaiveDate, NaiveDateTime};
use serde_json::Value;

use danywhere_core::notices::{Notice, NoticeCode, NoticeSource};
use danywhere_core::settings::SettingsFile;

/// The key of the settings in the file.
const SETTINGS_KEY: &str = "settings";
/// The folder of the backups, beside the file.
const BACKUP_FOLDER: &str = "settings-backups";
/// The time in the names of the backups and of the files set aside.
const STAMP: &str = "%Y%m%d-%H%M%S";
/// How long a change waits for further ones before it is written, as the
/// store plugin's auto save did.
const SAVE_DELAY: Duration = Duration::from_millis(100);
/// A run backs up what is on disk when its last backup is this old.
const BACKUP_EVERY_HOURS: i64 = 24;
/// The newest backups, which all stay.
const KEEP_NEWEST: usize = 3;
/// The most backups kept.
const KEEP_AT_MOST: usize = 10;
/// How often a file that exists but can't be read is tried again (another
/// program may hold it for a moment), and how long between the tries.
const READ_TRIES: usize = 3;
const READ_RETRY: Duration = Duration::from_millis(50);

/// The local time, for the names of the files set aside and of the backups.
pub type Clock = Arc<dyn Fn() -> NaiveDateTime + Send + Sync>;

/// How a [`SettingsDisk`] treats its file.
#[derive(Clone)]
pub struct Options {
    /// Reads the file and never changes anything on disk: for a one-shot
    /// run next to the running app (`--transcribe-file`, `--list-models`).
    pub passive: bool,
    pub clock: Clock,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            passive: false,
            clock: Arc::new(|| chrono::Local::now().naive_local()),
        }
    }
}

/// What opening the file found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opened {
    /// No file: a new installation.
    Fresh,
    /// The file held settings.
    Read,
    /// The file was unreadable and lies at `set_aside` now; the settings
    /// are those of `backup`.
    Restored { set_aside: PathBuf, backup: PathBuf },
    /// The file was unreadable and lies at `set_aside` now; there was no
    /// backup, so nothing is stored.
    Reset { set_aside: PathBuf },
    /// The file is unreadable and stays where it is, as it couldn't be set
    /// aside (`reason`) or this is a passive run: nothing is written.
    Blocked { reason: String },
}

/// Reports the outcome of writing the file ([`SettingsDisk::on_save`]).
type Report = Box<dyn Fn(&Result<(), String>) + Send + Sync>;

struct State {
    /// The file's keys and values.
    contents: BTreeMap<String, Value>,
    /// Counts the changes; the file on disk holds those up to `saved`.
    changed: u64,
    saved: u64,
    /// Whether a thread waits to write the changes.
    writer_waiting: bool,
    /// Why nothing is written in this run ([`Opened::Blocked`]).
    blocked: Option<String>,
    /// Whether the last write failed, so that only a change of the outcome
    /// is reported.
    failing: bool,
    /// When this run last made a backup or found none to be due.
    backed_up: NaiveDateTime,
}

struct Shared {
    path: PathBuf,
    passive: bool,
    clock: Clock,
    state: Mutex<State>,
    /// Held while the file or a backup is written: one writer at a time.
    saving: Mutex<()>,
    report: Mutex<Option<Report>>,
}

/// The settings file at a path.
pub struct SettingsDisk {
    shared: Arc<Shared>,
    opened: Opened,
}

impl SettingsDisk {
    /// Opens the file at `path`.
    pub fn open(path: impl Into<PathBuf>) -> Self {
        Self::open_with(path, Options::default())
    }

    /// [`open`](Self::open) with `options`.
    pub fn open_with(path: impl Into<PathBuf>, options: Options) -> Self {
        let path = path.into();
        let now = (options.clock)();
        if !options.passive {
            remove_stale_temporaries(&path);
        }
        let mut contents = BTreeMap::new();
        let mut blocked = None;
        let mut unsaved = false;
        let opened = match read_file(&path) {
            FileRead::Missing => Opened::Fresh,
            FileRead::Settings {
                contents: read,
                bytes,
            } => {
                contents = read;
                if !options.passive {
                    back_up(&path, &bytes, now);
                }
                Opened::Read
            }
            FileRead::Unreadable(reason) if options.passive => {
                log::warn!("The settings file is unreadable ({reason}); this run leaves it alone");
                let reason = format!("the settings file is unreadable ({reason})");
                blocked = Some(reason.clone());
                Opened::Blocked { reason }
            }
            FileRead::Unreadable(reason) => match set_aside(&path, now) {
                Err(error) => {
                    log::error!(
                        "The settings file is unreadable ({reason}) and can't be moved aside \
                         ({error}); nothing is written in this run"
                    );
                    let reason = format!(
                        "the settings file is unreadable ({reason}) and can't be moved aside: {error}"
                    );
                    blocked = Some(reason.clone());
                    Opened::Blocked { reason }
                }
                Ok(set_aside) => {
                    log::error!(
                        "The settings file was unreadable ({reason}); moved aside to {}",
                        set_aside.display()
                    );
                    match newest_readable_backup(&path) {
                        Some((backup, read, bytes)) => {
                            log::warn!("Settings restored from the backup {}", backup.display());
                            contents = read;
                            if let Err(error) = write_atomically(&path, &bytes) {
                                log::error!("Cannot write the restored settings file: {error}");
                                unsaved = true;
                            }
                            Opened::Restored { set_aside, backup }
                        }
                        None => {
                            log::warn!("No readable backup of the settings");
                            Opened::Reset { set_aside }
                        }
                    }
                }
            },
        };
        let failing = blocked.is_some();
        Self {
            shared: Arc::new(Shared {
                path,
                passive: options.passive,
                clock: options.clock,
                state: Mutex::new(State {
                    contents,
                    changed: u64::from(unsaved),
                    saved: 0,
                    writer_waiting: false,
                    blocked,
                    failing,
                    backed_up: now,
                }),
                saving: Mutex::new(()),
                report: Mutex::new(None),
            }),
            opened,
        }
    }

    /// What opening the file found.
    pub fn opened(&self) -> &Opened {
        &self.opened
    }

    /// The file's path.
    pub fn path(&self) -> &Path {
        &self.shared.path
    }

    /// The backups of the file, newest first.
    pub fn backups(&self) -> Vec<PathBuf> {
        backups_of(&self.shared.path)
            .into_iter()
            .map(|(_, path)| path)
            .collect()
    }

    /// Calls `report` when writing the file starts to fail, with the
    /// error, and when it works again.
    pub fn on_save(&self, report: impl Fn(&Result<(), String>) + Send + Sync + 'static) {
        *lock(&self.shared.report) = Some(Box::new(report));
    }

    /// Writes what is not yet on disk; returns when it is there.
    pub fn flush(&self) -> Result<(), String> {
        self.shared.save()
    }

    /// [`flush`](Self::flush) at the end of a run, and a backup of what the
    /// run leaves.
    pub fn finish(&self) -> Result<(), String> {
        let flushed = self.shared.save();
        if flushed.is_ok() {
            self.shared.back_up_what_is_on_disk();
        }
        flushed
    }
}

impl Drop for SettingsDisk {
    fn drop(&mut self) {
        let _ = self.shared.save();
    }
}

impl SettingsFile for SettingsDisk {
    fn read(&self) -> Option<Value> {
        lock(&self.shared.state).contents.get(SETTINGS_KEY).cloned()
    }

    fn write(&self, value: Value) {
        let mut state = lock(&self.shared.state);
        state.contents.insert(SETTINGS_KEY.to_string(), value);
        state.changed += 1;
        if self.shared.passive || state.writer_waiting {
            return;
        }
        state.writer_waiting = true;
        drop(state);
        let shared = self.shared.clone();
        let spawned = std::thread::Builder::new()
            .name("settings-file".to_string())
            .spawn(move || shared.save_when_quiet());
        if let Err(error) = spawned {
            log::error!("Cannot start the settings file's writer: {error}");
            lock(&self.shared.state).writer_waiting = false;
            let _ = self.shared.save();
        }
    }
}

impl Shared {
    /// Waits until no change came for [`SAVE_DELAY`], then writes.
    fn save_when_quiet(&self) {
        loop {
            let before = lock(&self.state).changed;
            std::thread::sleep(SAVE_DELAY);
            let mut state = lock(&self.state);
            if state.changed == before {
                state.writer_waiting = false;
                break;
            }
        }
        let _ = self.save();
    }

    /// Writes the contents when they are newer than the file.
    fn save(&self) -> Result<(), String> {
        if self.passive {
            return Ok(());
        }
        let _saving = lock(&self.saving);
        let (bytes, generation) = {
            let state = lock(&self.state);
            if let Some(reason) = &state.blocked {
                return Err(reason.clone());
            }
            if state.saved == state.changed {
                return Ok(());
            }
            let bytes = serde_json::to_vec_pretty(&state.contents)
                .map_err(|error| format!("Cannot encode the settings file: {error}"));
            (bytes, state.changed)
        };
        self.back_up_if_due();
        let result = bytes.and_then(|bytes| {
            write_atomically(&self.path, &bytes)
                .map_err(|error| format!("Cannot write the settings file: {error}"))
        });
        let changed_outcome = {
            let mut state = lock(&self.state);
            if result.is_ok() {
                state.saved = state.saved.max(generation);
            }
            let changed_outcome = state.failing != result.is_err();
            state.failing = result.is_err();
            changed_outcome
        };
        if let Err(error) = &result {
            log::error!("{error}");
        }
        if changed_outcome {
            if let Some(report) = lock(&self.report).as_ref() {
                report(&result);
            }
        }
        result
    }

    /// During a long run: a backup of what is on disk, once in
    /// [`BACKUP_EVERY_HOURS`]. Called with `saving` held.
    fn back_up_if_due(&self) {
        let now = (self.clock)();
        {
            let mut state = lock(&self.state);
            if now - state.backed_up < chrono::Duration::hours(BACKUP_EVERY_HOURS) {
                return;
            }
            state.backed_up = now;
        }
        if let FileRead::Settings { bytes, .. } = read_file(&self.path) {
            back_up(&self.path, &bytes, now);
        }
    }

    /// A backup of the file as it is now, when it holds settings.
    fn back_up_what_is_on_disk(&self) {
        if self.passive || lock(&self.state).blocked.is_some() {
            return;
        }
        let _saving = lock(&self.saving);
        let now = (self.clock)();
        if let FileRead::Settings { bytes, .. } = read_file(&self.path) {
            back_up(&self.path, &bytes, now);
            lock(&self.state).backed_up = now;
        }
    }
}

/// The notice for what opening the file found, if the user must hear of
/// it.
pub fn opened_notice(opened: &Opened) -> Option<Notice> {
    let (code, detail) = match opened {
        Opened::Fresh | Opened::Read => return None,
        Opened::Restored { set_aside, .. } => (
            NoticeCode::SettingsRestored,
            set_aside.display().to_string(),
        ),
        Opened::Reset { set_aside } => (NoticeCode::SettingsReset, set_aside.display().to_string()),
        Opened::Blocked { reason } => (NoticeCode::SettingsNotSaved, reason.clone()),
    };
    Some(Notice::new(code, NoticeSource::SettingsFile).with_detail(detail))
}

/// The notice for the outcome of a write: one while writing fails, none
/// once it works again.
pub fn save_notice(outcome: &Result<(), String>) -> Option<Notice> {
    let error = outcome.as_ref().err()?;
    Some(
        Notice::new(NoticeCode::SettingsNotSaved, NoticeSource::SettingsSave)
            .with_detail(error.clone()),
    )
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a file holds.
enum FileRead {
    Missing,
    /// The file's keys, with settings among them, and its bytes.
    Settings {
        contents: BTreeMap<String, Value>,
        bytes: Vec<u8>,
    },
    /// Why no settings can be read from it; never the contents, which may
    /// hold secrets.
    Unreadable(String),
}

fn read_file(path: &Path) -> FileRead {
    let mut tries = 0;
    let bytes = loop {
        tries += 1;
        match std::fs::read(path) {
            Ok(bytes) => break bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return FileRead::Missing,
            Err(error) if tries >= READ_TRIES => {
                return FileRead::Unreadable(format!("it can't be read: {error}"))
            }
            Err(_) => std::thread::sleep(READ_RETRY),
        }
    };
    parse(bytes)
}

fn parse(bytes: Vec<u8>) -> FileRead {
    if bytes.is_empty() {
        return FileRead::Unreadable("it is empty".to_string());
    }
    match serde_json::from_slice::<BTreeMap<String, Value>>(&bytes) {
        // serde's message names only where it broke, not the content.
        Err(error) => FileRead::Unreadable(format!(
            "no JSON object at line {}, column {}",
            error.line(),
            error.column()
        )),
        Ok(contents) if !contents.get(SETTINGS_KEY).is_some_and(Value::is_object) => {
            FileRead::Unreadable("it holds no settings".to_string())
        }
        Ok(contents) => FileRead::Settings { contents, bytes },
    }
}

/// The file's name without its extension, and the extension with its dot.
fn name_parts(path: &Path) -> (String, String) {
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "settings".to_string());
    let extension = path
        .extension()
        .map(|extension| format!(".{}", extension.to_string_lossy()))
        .unwrap_or_default();
    (stem, extension)
}

fn folder_of(path: &Path) -> &Path {
    path.parent().unwrap_or_else(|| Path::new("."))
}

/// Moves an unreadable file to a name of its own beside it, with the time
/// in it (`history.db` becomes `history.unreadable-20261205-041500.db`); a
/// file already there keeps its name. Public for the other files of the
/// app's data folder that must never be overwritten unread.
pub fn set_aside(path: &Path, now: NaiveDateTime) -> std::io::Result<PathBuf> {
    let (stem, extension) = name_parts(path);
    let stamp = now.format(STAMP);
    let mut target = folder_of(path).join(format!("{stem}.unreadable-{stamp}{extension}"));
    let mut count = 1;
    while target.exists() {
        count += 1;
        target = folder_of(path).join(format!("{stem}.unreadable-{stamp}-{count}{extension}"));
    }
    std::fs::rename(path, &target)?;
    Ok(target)
}

fn temporary_for(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    folder_of(path).join(format!(".{name}.{}.tmp", std::process::id()))
}

/// Removes temporary files of earlier runs that ended while writing.
fn remove_stale_temporaries(path: &Path) {
    let Some(name) = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
    else {
        return;
    };
    let prefix = format!(".{name}.");
    let Ok(entries) = std::fs::read_dir(folder_of(path)) else {
        return;
    };
    for entry in entries.flatten() {
        let entry_name = entry.file_name().to_string_lossy().into_owned();
        if entry_name.starts_with(&prefix) && entry_name.ends_with(".tmp") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Writes `bytes` into a temporary file beside `path`, readable by the user
/// only, flushes it to the disk and renames it over `path`.
fn write_atomically(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let folder = folder_of(path);
    create_private_folder(folder)?;
    let temporary = temporary_for(path);
    let _ = std::fs::remove_file(&temporary);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let written = options
        .open(&temporary)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()
        })
        .and_then(|()| std::fs::rename(&temporary, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&temporary);
        return written;
    }
    // The rename itself reaches the disk with the folder.
    #[cfg(unix)]
    if let Ok(folder) = std::fs::File::open(folder) {
        let _ = folder.sync_all();
    }
    Ok(())
}

/// Creates `folder` if it is missing, for the user only.
fn create_private_folder(folder: &Path) -> std::io::Result<()> {
    if folder.is_dir() {
        return Ok(());
    }
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(folder)
}

fn backup_folder(path: &Path) -> PathBuf {
    folder_of(path).join(BACKUP_FOLDER)
}

/// The backups of the file at `path` with their times, newest first.
fn backups_of(path: &Path) -> Vec<(NaiveDateTime, PathBuf)> {
    let (stem, extension) = name_parts(path);
    let prefix = format!("{stem}.");
    let Ok(entries) = std::fs::read_dir(backup_folder(path)) else {
        return Vec::new();
    };
    let mut backups: Vec<(NaiveDateTime, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let stamp = name.strip_prefix(&prefix)?.strip_suffix(&extension)?;
            let time = NaiveDateTime::parse_from_str(stamp, STAMP).ok()?;
            Some((time, entry.path()))
        })
        .collect();
    backups.sort_by_key(|backup| std::cmp::Reverse(backup.0));
    backups
}

/// Keeps `bytes`, a readable settings file, as the backup of `now`, unless
/// the newest backup holds the same; then thins the backups out
/// ([`kept`]). A failure is logged: a backup must never stop the app.
fn back_up(path: &Path, bytes: &[u8], now: NaiveDateTime) {
    let backups = backups_of(path);
    if let Some((_, newest)) = backups.first() {
        if std::fs::read(newest).is_ok_and(|held| held == bytes) {
            return;
        }
    }
    let (stem, extension) = name_parts(path);
    let target = backup_folder(path).join(format!("{stem}.{}{extension}", now.format(STAMP)));
    if let Err(error) = write_atomically(&target, bytes) {
        log::warn!("Cannot back up the settings file: {error}");
        return;
    }
    let backups = backups_of(path);
    let times: Vec<NaiveDateTime> = backups.iter().map(|(time, _)| *time).collect();
    let keep = kept(&times);
    for (time, backup) in &backups {
        if !keep.contains(time) {
            let _ = std::fs::remove_file(backup);
        }
    }
}

/// The backups that stay, of those made at `times` (newest first): the
/// [`KEEP_NEWEST`] newest, so that the last few runs can be gone back to,
/// and of the older ones the last of each day, so that many restarts in a
/// row don't push out the state of the days before; [`KEEP_AT_MOST`] in
/// all.
fn kept(times: &[NaiveDateTime]) -> Vec<NaiveDateTime> {
    let mut days: Vec<NaiveDate> = Vec::new();
    let mut keep = Vec::new();
    for (index, time) in times.iter().enumerate() {
        let last_of_its_day = !days.contains(&time.date());
        if last_of_its_day {
            days.push(time.date());
        }
        if (index < KEEP_NEWEST || last_of_its_day) && keep.len() < KEEP_AT_MOST {
            keep.push(*time);
        }
    }
    keep
}

/// The newest backup settings can be read from: its path, keys and bytes.
fn newest_readable_backup(path: &Path) -> Option<(PathBuf, BTreeMap<String, Value>, Vec<u8>)> {
    backups_of(path)
        .into_iter()
        .find_map(|(_, backup)| match read_file(&backup) {
            FileRead::Settings { contents, bytes } => Some((backup, contents, bytes)),
            _ => {
                log::warn!("The settings backup {} is unreadable", backup.display());
                None
            }
        })
}

#[cfg(test)]
mod tests;
