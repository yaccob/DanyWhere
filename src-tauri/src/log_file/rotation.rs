//! The log's files in their folder: `danywhere.log` holds the newest lines,
//! and when it is full it is kept under the time it ended,
//! `danywhere_2026-12-15_10-00-00.log` (UTC; a second file of the same
//! second gets `_2`, `_3`, … after it), and a new `danywhere.log` begins.
//! At most [`LIMITS`]`.files` files of at most [`LIMITS`]`.file_bytes`
//! each: the oldest goes first. Every file is for the user only.
//!
//! A folder that can't be made or written leaves the app running: its
//! lines are dropped, and the folder is tried again after
//! [`RETRY_AFTER_SECONDS`]. Writes the lines tauri-plugin-log formats, as
//! the writer of its target (`TargetKind::Dispatch`), in place of the
//! plugin's own files, whose rotation overwrites a file when two end in the
//! same second and whose setup fails the app's start where the folder
//! can't be written.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, NaiveDateTime, Utc};

use super::LOG_FILE_NAME;

/// How many files the log keeps, `danywhere.log` included, and how large
/// each may grow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub file_bytes: u64,
    pub files: usize,
}

/// Ten files of 2 MB: 20 MB at most, more than a day of dictating with the
/// log level Debug.
pub const LIMITS: Limits = Limits {
    file_bytes: 2_000_000,
    files: 10,
};

/// How long lines are dropped after the folder couldn't be written, before
/// it is tried again.
pub const RETRY_AFTER_SECONDS: i64 = 30;

/// The time in an older file's name.
const STAMP: &str = "%Y-%m-%d_%H-%M-%S";

/// The log's files, written one record at a time: a record is gathered by
/// `write` and goes to the file at `flush`, whole, as fern calls them.
pub struct LogFiles {
    dir: PathBuf,
    limits: Limits,
    now: Box<dyn Fn() -> DateTime<Utc> + Send>,
    file: Option<File>,
    size: u64,
    buffer: Vec<u8>,
    retry_at: Option<DateTime<Utc>>,
}

impl LogFiles {
    /// Opens the log in `dir`, never failing: a full `danywhere.log`, as an
    /// earlier version or start may leave it, is kept as the newest older
    /// file, and older files beyond the limit go.
    pub fn open(dir: &Path, limits: Limits, now: Box<dyn Fn() -> DateTime<Utc> + Send>) -> Self {
        let mut files = LogFiles {
            dir: dir.to_path_buf(),
            limits: Limits {
                file_bytes: limits.file_bytes.max(1),
                files: limits.files.max(1),
            },
            now,
            file: None,
            size: 0,
            buffer: Vec::new(),
            retry_at: None,
        };
        files.start();
        files
    }

    fn current(&self) -> PathBuf {
        self.dir.join(format!("{LOG_FILE_NAME}.log"))
    }

    /// Makes the folder, opens `danywhere.log` and leaves at most the
    /// limit's files; on a failure the lines wait for the next try.
    fn start(&mut self) {
        let opened = create_private_folder(&self.dir).and_then(|()| {
            for path in self.archives().into_iter().map(|(path, _)| path) {
                let _ = make_private(&path);
            }
            self.open_current()?;
            if self.size >= self.limits.file_bytes {
                self.rotate()?;
            } else {
                self.prune(self.limits.files - 1);
            }
            Ok(())
        });
        if opened.is_err() {
            self.give_up_for_now();
        }
    }

    fn open_current(&mut self) -> std::io::Result<()> {
        let path = self.current();
        let mut options = OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(&path)?;
        // A file an earlier version made keeps the mode it was made with.
        make_private(&path)?;
        self.size = file.metadata()?.len();
        self.file = Some(file);
        Ok(())
    }

    /// Keeps `danywhere.log` under the next older file's name and begins a
    /// new one.
    fn rotate(&mut self) -> std::io::Result<()> {
        if let Some(mut file) = self.file.take() {
            let _ = file.flush();
        }
        // Room for the file about to be kept.
        self.prune(self.limits.files.saturating_sub(2));
        let target = self.next_archive();
        fs::rename(self.current(), target)?;
        self.open_current()
    }

    /// The name the full `danywhere.log` gets: the time it ended, after
    /// every older file's name even when two end in the same second or the
    /// clock was set back.
    fn next_archive(&self) -> PathBuf {
        let now = (self.now)().naive_utc();
        let mut order = (now, 1);
        if let Some((_, newest)) = self.archives().last() {
            if *newest >= order {
                order = (newest.0, newest.1 + 1);
            }
        }
        loop {
            let path = self.dir.join(archive_name(order));
            if !path.exists() {
                return path;
            }
            order.1 += 1;
        }
    }

    /// The older files, oldest first.
    fn archives(&self) -> Vec<(PathBuf, (NaiveDateTime, u32))> {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut found: Vec<(PathBuf, (NaiveDateTime, u32))> = entries
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .filter_map(|entry| {
                let order = archive_order(&entry.file_name().to_string_lossy())?;
                Some((entry.path(), order))
            })
            .collect();
        found.sort_by_key(|(_, order)| *order);
        found
    }

    /// Removes the oldest files until at most `keep` older files are left.
    fn prune(&self, keep: usize) {
        let archives = self.archives();
        let excess = archives.len().saturating_sub(keep);
        for (path, _) in archives.into_iter().take(excess) {
            let _ = fs::remove_file(path);
        }
    }

    fn give_up_for_now(&mut self) {
        self.file = None;
        self.size = 0;
        self.retry_at = Some((self.now)() + Duration::seconds(RETRY_AFTER_SECONDS));
    }

    fn write_record(&mut self) -> std::io::Result<()> {
        if self.file.is_none() {
            if self.retry_at.is_some_and(|at| (self.now)() < at) {
                return Ok(());
            }
            self.start();
        }
        if self.file.is_none() {
            return Ok(());
        }
        let limit = self.limits.file_bytes as usize;
        if self.buffer.len() > limit {
            // One record larger than a file: its start, ending its line.
            self.buffer.truncate(limit.saturating_sub(1));
            self.buffer.push(b'\n');
            self.buffer.truncate(limit);
        }
        if self.size != 0 && self.size + self.buffer.len() as u64 > self.limits.file_bytes {
            self.rotate()?;
        }
        if let Some(file) = self.file.as_mut() {
            file.write_all(&self.buffer)?;
            self.size += self.buffer.len() as u64;
        }
        Ok(())
    }
}

impl Write for LogFiles {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.buffer.extend_from_slice(buf);
        Ok(buf.len())
    }

    /// Writes the gathered record. A log has nobody to tell of its own
    /// failure: a record it can't write is dropped, and the folder is tried
    /// again later.
    fn flush(&mut self) -> std::io::Result<()> {
        if self.buffer.is_empty() {
            return Ok(());
        }
        if self.write_record().is_err() {
            self.give_up_for_now();
        }
        self.buffer.clear();
        Ok(())
    }
}

/// The order of an older file by its name, `danywhere_<time>.log` or
/// `danywhere_<time>_<n>.log` with `n` from 2; `None` for any other name,
/// which the log never removes.
pub fn archive_order(name: &str) -> Option<(NaiveDateTime, u32)> {
    let rest = name
        .strip_prefix(LOG_FILE_NAME)?
        .strip_prefix('_')?
        .strip_suffix(".log")?;
    let (stamp, count) = match rest.get(19..) {
        Some("") => (rest, 1),
        Some(tail) => {
            let digits = tail.strip_prefix('_')?;
            if digits.starts_with('0') || !digits.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            let count: u32 = digits.parse().ok()?;
            if count < 2 {
                return None;
            }
            (&rest[..19], count)
        }
        None => return None,
    };
    let time = NaiveDateTime::parse_from_str(stamp, STAMP).ok()?;
    // Only the form this module writes.
    (time.format(STAMP).to_string() == stamp).then_some((time, count))
}

fn archive_name((time, count): (NaiveDateTime, u32)) -> String {
    let stamp = time.format(STAMP);
    if count <= 1 {
        format!("{LOG_FILE_NAME}_{stamp}.log")
    } else {
        format!("{LOG_FILE_NAME}_{stamp}_{count}.log")
    }
}

/// Creates the folder where it is missing, for the user only; one that is
/// there keeps its mode.
fn create_private_folder(dir: &Path) -> std::io::Result<()> {
    if dir.is_dir() {
        return Ok(());
    }
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir)
}

/// Makes a log file readable and writable by its user only. On Windows the
/// log lies in the user's own profile, which other users can't read.
fn make_private(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(path)?.permissions().mode() & 0o777;
        if mode != 0o600 {
            fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        }
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

#[cfg(test)]
mod tests;
