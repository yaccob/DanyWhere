//! DanyWhere: opening History at the start, whatever state its database is
//! in (review finding 8). The app must start and dictate without History.
//!
//! - A file SQLite can't read as a database (cut off after a full disk,
//!   overwritten) is moved aside beside it, with the time in its name
//!   (`history.unreadable-20261205-041500.db`, the same form as the
//!   settings file's), and History starts empty. A notice says where the
//!   file is; DanyWhere never deletes it.
//! - A file another program holds, or a folder that isn't writable, leaves
//!   History unavailable: nothing is moved, a notice says so, and the next
//!   use of History tries again, at most every [`RETRY_EVERY`].

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{bail, Result};
use chrono::{Local, NaiveDateTime};
use danywhere_core::events::EventSink;
use danywhere_core::notice_board::NoticeBoard;
use danywhere_core::notices::{Notice, NoticeCode, NoticeSource};
use log::{error, info, warn};
use rusqlite::ErrorCode;

use crate::history::{HistoryManager, StorageLimit};
// The settings file's: a file set aside has the same form whatever it held.
use crate::private_file::set_aside;

/// How often an unavailable History is tried again, at most.
pub const RETRY_EVERY: Duration = Duration::from_secs(30);
/// How long opening History waits for another program's lock.
pub const BUSY_TIMEOUT: Duration = Duration::from_secs(5);
/// The files SQLite keeps beside a database, which go along with it.
const COMPANIONS: [&str; 3] = ["-journal", "-wal", "-shm"];

/// How History opened at the start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryStart {
    /// As it was, or new.
    Opened,
    /// Its file couldn't be read as a database: it is now `file`, and
    /// History started empty.
    SetAside { file: PathBuf },
    /// It can't be opened now; dictating works without it, and its next
    /// use tries again.
    Unavailable,
}

/// The waits of [`HistoryManager::open_or_recover_with`]; tests shorten
/// them.
#[derive(Debug, Clone, Copy)]
pub struct Waits {
    pub retry_every: Duration,
    pub busy_timeout: Duration,
}

impl Default for Waits {
    fn default() -> Self {
        Self {
            retry_every: RETRY_EVERY,
            busy_timeout: BUSY_TIMEOUT,
        }
    }
}

/// Whether History's database is open for use, and what trying again
/// needs while it isn't.
pub struct Availability {
    open: AtomicBool,
    /// When it was last tried; one try at a time.
    last_try: Mutex<Option<Instant>>,
    notices: Option<Arc<dyn NoticeBoard>>,
    waits: Waits,
}

impl Availability {
    /// Open from the start, telling no one ([`HistoryManager::open`]).
    pub(crate) fn open() -> Self {
        Self {
            open: AtomicBool::new(true),
            last_try: Mutex::new(None),
            notices: None,
            waits: Waits::default(),
        }
    }

    fn recovering(notices: Arc<dyn NoticeBoard>, waits: Waits) -> Self {
        Self {
            open: AtomicBool::new(false),
            last_try: Mutex::new(None),
            notices: Some(notices),
            waits,
        }
    }

    pub(crate) fn busy_timeout(&self) -> Duration {
        self.waits.busy_timeout
    }

    fn raise(&self, notice: Notice) {
        if let Some(notices) = &self.notices {
            notices.raise(notice);
        }
    }
}

impl HistoryManager {
    /// History in `app_data_dir`, opened whatever state its database is in
    /// (see the module); notices go to `notices`, and `now` names a file
    /// moved aside.
    pub fn open_or_recover(
        app_data_dir: &Path,
        events: Arc<dyn EventSink>,
        storage_limit: StorageLimit,
        notices: Arc<dyn NoticeBoard>,
        now: NaiveDateTime,
    ) -> (Self, HistoryStart) {
        Self::open_or_recover_with(
            app_data_dir,
            events,
            storage_limit,
            notices,
            now,
            Waits::default(),
        )
    }

    /// [`Self::open_or_recover`] with its waits.
    pub fn open_or_recover_with(
        app_data_dir: &Path,
        events: Arc<dyn EventSink>,
        storage_limit: StorageLimit,
        notices: Arc<dyn NoticeBoard>,
        now: NaiveDateTime,
        waits: Waits,
    ) -> (Self, HistoryStart) {
        let history = Self::unopened(
            app_data_dir,
            events,
            storage_limit,
            Availability::recovering(notices, waits),
        );
        let existed = history.db_path().is_file();
        let mut told = Vec::new();
        let start = history.try_open(now, &mut told);
        for notice in told {
            history.availability.raise(notice);
        }
        // Only a database opened as it was names the recordings beside it
        // (`recordings_without_entry`); one set aside, a new one or one
        // opened later on does not.
        if start == HistoryStart::Opened {
            history.mark_opened(existed);
        }
        *history
            .availability
            .last_try
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
        if start == HistoryStart::Unavailable {
            history.availability.raise(
                Notice::new(NoticeCode::HistoryUnavailable, NoticeSource::History)
                    .with_detail(history.db_path().display().to_string()),
            );
        }
        (history, start)
    }

    /// Whether History's database is open for use now.
    pub fn is_available(&self) -> bool {
        self.availability.open.load(Ordering::Acquire)
    }

    /// Ok once History's database is open; while it isn't, tries to open it
    /// again when the last try is [`Waits::retry_every`] ago, else fails at
    /// once, so a held file costs its wait once and not on every use.
    pub(crate) fn ensure_available(&self) -> Result<()> {
        if self.is_available() {
            return Ok(());
        }
        let mut last_try = self
            .availability
            .last_try
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if self.is_available() {
            return Ok(());
        }
        if last_try.is_some_and(|at| at.elapsed() < self.availability.waits.retry_every) {
            bail!("History is unavailable; it is tried again later");
        }
        *last_try = Some(Instant::now());
        let mut told = Vec::new();
        let start = self.try_open(Local::now().naive_local(), &mut told);
        // DanyWhere: told once the try let go of its lock: a notice goes to
        // the tray, which may wait for the main thread, and the main thread
        // comes here too (deleting a version on the page History, say).
        drop(last_try);
        for notice in told {
            self.availability.raise(notice);
        }
        match start {
            HistoryStart::Unavailable => bail!("History is still unavailable"),
            HistoryStart::Opened => {
                info!("History is available again");
                if let Some(notices) = &self.availability.notices {
                    notices.clear_matching(
                        NoticeSource::History,
                        Some(NoticeCode::HistoryUnavailable),
                    );
                }
                Ok(())
            }
            // Its notice replaces the one that said History was unavailable.
            HistoryStart::SetAside { .. } => Ok(()),
        }
    }

    /// Prepares the database; moves a file that is no database aside and
    /// starts a new one. Marks History open unless it is unavailable, and
    /// puts the notice of a file moved aside into `told`, for the caller to
    /// raise once it holds no lock.
    fn try_open(&self, now: NaiveDateTime, told: &mut Vec<Notice>) -> HistoryStart {
        let start = match self.prepare() {
            Ok(()) => HistoryStart::Opened,
            Err(e) if is_unreadable(&e) => {
                warn!("History's database can't be read as one ({e}); moving it aside");
                match set_aside_database(self.db_path(), now) {
                    Ok(file) => {
                        warn!(
                            "History's unreadable database is kept as {}",
                            file.display()
                        );
                        told.push(
                            Notice::new(NoticeCode::HistorySetAside, NoticeSource::History)
                                .with_detail(file.display().to_string()),
                        );
                        match self.prepare() {
                            Ok(()) => HistoryStart::SetAside { file },
                            Err(e) => {
                                error!("A new History couldn't be opened either: {e}");
                                HistoryStart::Unavailable
                            }
                        }
                    }
                    Err(e) => {
                        error!("History's unreadable database couldn't be moved aside: {e}");
                        HistoryStart::Unavailable
                    }
                }
            }
            Err(e) => {
                warn!("History can't be opened now: {e}");
                HistoryStart::Unavailable
            }
        };
        if start != HistoryStart::Unavailable {
            self.availability.open.store(true, Ordering::Release);
        }
        start
    }
}

/// Whether SQLite said the file is no database or a damaged one. Anything
/// else (a lock, a folder that isn't writable, a full disk) may pass, so
/// the file stays where it is.
fn is_unreadable(error: &anyhow::Error) -> bool {
    let unreadable = |error: &rusqlite::Error| {
        matches!(
            error.sqlite_error_code(),
            Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt)
        )
    };
    error.chain().any(|cause| {
        cause
            .downcast_ref::<rusqlite::Error>()
            .is_some_and(unreadable)
            || matches!(
                cause.downcast_ref::<rusqlite_migration::Error>(),
                Some(rusqlite_migration::Error::RusqliteError { err, .. }) if unreadable(err)
            )
    })
}

/// Moves the database at `path` aside with the files SQLite keeps beside it
/// (`history.db-journal` becomes `history.unreadable-<time>.db-journal`);
/// where the database is now.
fn set_aside_database(path: &Path, now: NaiveDateTime) -> std::io::Result<PathBuf> {
    let target = set_aside(path, now)?;
    for companion in COMPANIONS {
        let from = with_suffix(path, companion);
        if from.exists() {
            let to = with_suffix(&target, companion);
            if let Err(e) = std::fs::rename(&from, &to) {
                warn!("Couldn't move {} aside: {e}", from.display());
            }
        }
    }
    Ok(target)
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;
    use danywhere_core::events::testing::RecordingSink;
    use danywhere_core::notice_board::testing::{NoticeCall, RecordingNotices};
    use danywhere_core::notices::{Notice, NoticeCode, NoticeSource};
    use danywhere_core::settings::RecordingStorageLimit;
    use rusqlite::Connection;
    use std::fs;

    const NOT_A_DATABASE: &[u8] = b"this is no SQLite database, only bytes of a cut-off file";

    fn now() -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, 5)
            .unwrap()
            .and_hms_opt(4, 15, 0)
            .unwrap()
    }

    fn limit() -> StorageLimit {
        Arc::new(RecordingStorageLimit::default)
    }

    /// History opened in `dir` with these waits, and its notices.
    fn recover(dir: &Path, waits: Waits) -> (HistoryManager, HistoryStart, Arc<RecordingNotices>) {
        let notices = Arc::new(RecordingNotices::default());
        let (history, start) = HistoryManager::open_or_recover_with(
            dir,
            Arc::new(RecordingSink::default()),
            limit(),
            notices.clone(),
            now(),
            waits,
        );
        (history, start, notices)
    }

    fn quick() -> Waits {
        Waits {
            retry_every: Duration::ZERO,
            busy_timeout: Duration::from_millis(50),
        }
    }

    fn entries(history: &HistoryManager) -> i64 {
        history
            .get_connection()
            .expect("History opens")
            .query_row("SELECT COUNT(*) FROM transcription_history", [], |row| {
                row.get(0)
            })
            .expect("count entries")
    }

    fn files_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_readable_history_opens_as_before_without_a_notice() {
        let dir = tempfile::tempdir().unwrap();
        let (history, start, notices) = recover(dir.path(), quick());
        assert_eq!(start, HistoryStart::Opened);
        assert!(history.is_available());
        assert_eq!(entries(&history), 0);
        assert_eq!(notices.take(), vec![]);
    }

    #[test]
    fn a_file_that_is_no_database_is_set_aside_and_history_starts_empty() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("history.db"), NOT_A_DATABASE).unwrap();

        let (history, start, notices) = recover(dir.path(), quick());

        let set_aside = dir.path().join("history.unreadable-20261205-041500.db");
        assert_eq!(
            start,
            HistoryStart::SetAside {
                file: set_aside.clone()
            }
        );
        assert_eq!(fs::read(&set_aside).unwrap(), NOT_A_DATABASE, "kept whole");
        assert!(history.is_available());
        assert_eq!(entries(&history), 0, "a new, empty History");
        assert_eq!(
            notices.take(),
            vec![NoticeCall::Raise(
                Notice::new(NoticeCode::HistorySetAside, NoticeSource::History)
                    .with_detail(set_aside.display().to_string())
            )]
        );
    }

    #[test]
    fn what_sqlite_keeps_beside_the_file_goes_along_with_it() {
        // SQLite may remove these itself when it opens the file; what is
        // left when it is moved goes along.
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("history.db");
        fs::write(&db, NOT_A_DATABASE).unwrap();
        fs::write(dir.path().join("history.db-wal"), b"wal").unwrap();
        fs::write(dir.path().join("history.db-shm"), b"shm").unwrap();

        let moved = set_aside_database(&db, now()).unwrap();

        assert_eq!(
            moved,
            dir.path().join("history.unreadable-20261205-041500.db")
        );
        assert_eq!(
            files_in(dir.path()),
            vec![
                "history.unreadable-20261205-041500.db",
                "history.unreadable-20261205-041500.db-shm",
                "history.unreadable-20261205-041500.db-wal",
            ]
        );
        assert_eq!(
            fs::read(dir.path().join("history.unreadable-20261205-041500.db-wal")).unwrap(),
            b"wal"
        );
    }

    #[test]
    fn a_file_set_aside_before_in_the_same_second_keeps_its_name() {
        let dir = tempfile::tempdir().unwrap();
        let earlier = dir.path().join("history.unreadable-20261205-041500.db");
        fs::write(&earlier, b"earlier").unwrap();
        fs::write(dir.path().join("history.db"), NOT_A_DATABASE).unwrap();

        let (_history, start, _notices) = recover(dir.path(), quick());

        assert_eq!(
            start,
            HistoryStart::SetAside {
                file: dir.path().join("history.unreadable-20261205-041500-2.db")
            }
        );
        assert_eq!(fs::read(&earlier).unwrap(), b"earlier");
    }

    #[test]
    fn a_history_held_by_another_program_starts_unavailable_and_opens_once_free() {
        let dir = tempfile::tempdir().unwrap();
        HistoryManager::open(dir.path(), Arc::new(RecordingSink::default()), limit())
            .expect("a good History");
        let holder = Connection::open(dir.path().join("history.db")).unwrap();
        holder.execute_batch("BEGIN EXCLUSIVE").unwrap();

        let (history, start, notices) = recover(dir.path(), quick());

        assert_eq!(start, HistoryStart::Unavailable);
        assert!(!history.is_available());
        assert_eq!(
            files_in(dir.path()),
            vec!["history.db", "recordings"],
            "nothing set aside"
        );
        let file = dir.path().join("history.db").display().to_string();
        assert_eq!(
            notices.take(),
            vec![NoticeCall::Raise(
                Notice::new(NoticeCode::HistoryUnavailable, NoticeSource::History)
                    .with_detail(file)
            )]
        );
        assert!(history.get_connection().is_err(), "still held");

        holder.execute_batch("ROLLBACK").unwrap();
        drop(holder);
        assert_eq!(entries(&history), 0, "opens once free");
        assert!(history.is_available());
        assert_eq!(
            notices.take(),
            vec![NoticeCall::Clear(
                NoticeSource::History,
                Some(NoticeCode::HistoryUnavailable)
            )]
        );
    }

    #[test]
    fn a_held_history_costs_the_start_one_lock_wait_not_two() {
        // Found in Dev on 2026-12-05: with `history.db` held, the start
        // waited 10.5 s, twice the 5 s lock wait, before it registered the
        // shortcuts.
        let dir = tempfile::tempdir().unwrap();
        HistoryManager::open(dir.path(), Arc::new(RecordingSink::default()), limit())
            .expect("a good History");
        let holder = Connection::open(dir.path().join("history.db")).unwrap();
        holder.execute_batch("BEGIN EXCLUSIVE").unwrap();
        let wait = Duration::from_millis(1000);

        // One lock wait as this machine sleeps it. SQLite waits in many
        // short sleeps, and GitHub's macOS runner stretches every one of
        // them: there a wait of 2 s took 4.2 s (2026-12-06), so the start is
        // measured against this wait, not against the clock.
        let probe = Connection::open(dir.path().join("history.db")).unwrap();
        probe.busy_timeout(wait).unwrap();
        let began = Instant::now();
        let read: rusqlite::Result<i64> =
            probe.query_row("SELECT COUNT(*) FROM sqlite_master", [], |row| row.get(0));
        let one_wait = began.elapsed();
        assert!(read.is_err(), "the held file makes a read wait");
        drop(probe);

        let began = Instant::now();
        let (_history, start, _notices) = recover(
            dir.path(),
            Waits {
                retry_every: Duration::from_secs(3600),
                busy_timeout: wait,
            },
        );
        let took = began.elapsed();

        assert_eq!(start, HistoryStart::Unavailable);
        assert!(took >= wait, "it waits for the lock once ({took:?})");
        // Two waits take about twice one wait.
        assert!(
            took < one_wait * 3 / 2,
            "it waits for the lock only once: {took:?}, one wait here takes {one_wait:?}"
        );
    }

    #[test]
    fn an_unavailable_history_is_tried_again_only_after_a_while() {
        let dir = tempfile::tempdir().unwrap();
        HistoryManager::open(dir.path(), Arc::new(RecordingSink::default()), limit())
            .expect("a good History");
        let holder = Connection::open(dir.path().join("history.db")).unwrap();
        holder.execute_batch("BEGIN EXCLUSIVE").unwrap();
        let (history, start, _notices) = recover(
            dir.path(),
            Waits {
                retry_every: Duration::from_secs(3600),
                busy_timeout: Duration::from_millis(50),
            },
        );
        assert_eq!(start, HistoryStart::Unavailable);
        holder.execute_batch("ROLLBACK").unwrap();
        drop(holder);
        assert!(
            history.get_connection().is_err(),
            "no new try within the hour: a held file costs its wait once"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_is_not_writable_starts_unavailable_and_opens_once_it_is() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        fs::create_dir(&data).unwrap();
        fs::set_permissions(&data, fs::Permissions::from_mode(0o500)).unwrap();

        let (history, start, notices) = recover(&data, quick());

        fs::set_permissions(&data, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(start, HistoryStart::Unavailable);
        assert!(matches!(
            notices.take().as_slice(),
            [NoticeCall::Raise(Notice {
                code: NoticeCode::HistoryUnavailable,
                ..
            })]
        ));
        assert_eq!(entries(&history), 0, "opens once writable");
        assert!(data.join("recordings").is_dir());
    }

    /// DanyWhere: the notice boards' side of the tray, which may wait for
    /// the main thread: a notice raised waits until the "main thread" of
    /// the test ran it, once one is there.
    #[cfg(unix)]
    type Task = Box<dyn FnOnce() + Send>;

    #[cfg(unix)]
    #[derive(Default)]
    struct OnMain(std::sync::Mutex<Option<std::sync::mpsc::Sender<Task>>>);

    #[cfg(unix)]
    impl OnMain {
        fn tell(&self) {
            let (done, wait) = std::sync::mpsc::channel();
            let sent = self.0.lock().unwrap().as_ref().map(|main| {
                main.send(Box::new(move || {
                    let _ = done.send(());
                }))
            });
            if let Some(Ok(())) = sent {
                let _ = wait.recv();
            }
        }
    }

    #[cfg(unix)]
    impl NoticeBoard for OnMain {
        fn raise(&self, _notice: Notice) {
            self.tell();
        }
        fn raise_without_overlay(&self, _notice: Notice) {
            self.tell();
        }
        fn clear_matching(&self, _source: NoticeSource, _code: Option<NoticeCode>) {
            self.tell();
        }
    }

    /// DanyWhere: a try that sets a file aside tells of it once it let go
    /// of its lock, which the main thread wants too (deleting a version on
    /// the page History, say).
    #[cfg(unix)]
    #[test]
    fn a_try_tells_its_notice_once_it_let_go_of_its_lock() {
        use std::os::unix::fs::PermissionsExt;
        use std::sync::mpsc;
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        fs::create_dir(&data).unwrap();
        fs::set_permissions(&data, fs::Permissions::from_mode(0o500)).unwrap();
        let board = Arc::new(OnMain::default());
        let (history, start) = HistoryManager::open_or_recover_with(
            &data,
            Arc::new(RecordingSink::default()),
            limit(),
            board.clone(),
            now(),
            quick(),
        );
        fs::set_permissions(&data, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(start, HistoryStart::Unavailable);
        fs::write(data.join("history.db"), NOT_A_DATABASE).unwrap();

        let (main, tasks) = mpsc::channel();
        *board.0.lock().unwrap() = Some(main);
        let history = Arc::new(history);
        // A dictation's thread tries again, sets the file aside and tells.
        let worker = {
            let history = history.clone();
            std::thread::spawn(move || history.ensure_available().is_ok())
        };
        let (read, read_seen) = mpsc::channel();
        let main_thread = {
            let history = history.clone();
            std::thread::spawn(move || {
                let told: Task = tasks
                    .recv_timeout(Duration::from_secs(3))
                    .expect("the file set aside is told");
                // A click on the page History that isn't `async` reads it.
                let _ = read.send(history.ensure_available().is_ok());
                told();
                while let Ok(task) = tasks.recv_timeout(Duration::from_millis(300)) {
                    task();
                }
            })
        };
        let read = read_seen.recv_timeout(Duration::from_secs(3));
        assert_eq!(
            read,
            Ok(true),
            "the main thread waited for a try that waited for it"
        );
        assert!(worker.join().unwrap());
        main_thread.join().unwrap();
    }

    // Together with `recordings_without_entry` (branch
    // fix/cancelled-dictation-leaves-no-recording): only a History the start
    // opened as it was names the recordings beside it, so only then does a
    // recording no entry names get one.

    /// A recording left from an earlier run, which no entry names.
    fn leave_recording(dir: &Path) {
        let recordings = dir.join("recordings");
        fs::create_dir_all(&recordings).unwrap();
        fs::write(recordings.join("handy-1700000000.opus"), b"not audio").unwrap();
    }

    #[test]
    fn a_history_opened_as_it_was_gives_a_recording_without_entry_one() {
        let dir = tempfile::tempdir().unwrap();
        HistoryManager::open(dir.path(), Arc::new(RecordingSink::default()), limit())
            .expect("a good History");
        leave_recording(dir.path());

        let (history, start, _) = recover(dir.path(), quick());

        assert_eq!(start, HistoryStart::Opened);
        assert!(history.there_before().is_some(), "history.db was there");
        assert_eq!(history.keep_recordings_without_entry().unwrap().len(), 1);
    }

    #[test]
    fn a_new_history_gives_no_recording_an_entry() {
        let dir = tempfile::tempdir().unwrap();
        leave_recording(dir.path());

        let (history, start, _) = recover(dir.path(), quick());

        assert_eq!(start, HistoryStart::Opened);
        assert!(history.there_before().is_none(), "history.db is new");
        assert_eq!(history.keep_recordings_without_entry().unwrap(), vec![]);
    }

    #[test]
    fn a_history_set_aside_gives_no_recording_an_entry() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("history.db"), NOT_A_DATABASE).unwrap();
        leave_recording(dir.path());

        let (history, start, _) = recover(dir.path(), quick());

        assert!(matches!(start, HistoryStart::SetAside { .. }));
        assert!(
            history.there_before().is_none(),
            "the recordings may belong to the file set aside"
        );
        assert_eq!(history.keep_recordings_without_entry().unwrap(), vec![]);
    }

    #[test]
    fn a_history_unavailable_at_the_start_gives_no_recording_an_entry_once_free() {
        let dir = tempfile::tempdir().unwrap();
        HistoryManager::open(dir.path(), Arc::new(RecordingSink::default()), limit())
            .expect("a good History");
        leave_recording(dir.path());
        let holder = Connection::open(dir.path().join("history.db")).unwrap();
        holder.execute_batch("BEGIN EXCLUSIVE").unwrap();

        let (history, start, _) = recover(dir.path(), quick());
        assert_eq!(start, HistoryStart::Unavailable);

        holder.execute_batch("ROLLBACK").unwrap();
        drop(holder);
        assert_eq!(entries(&history), 0, "opens once free");
        assert!(history.there_before().is_none(), "not made up for later");
        assert_eq!(history.keep_recordings_without_entry().unwrap(), vec![]);
    }

    // ---- DanyWhere: the index of History's choice "Profile" -------------

    /// A History in `dir` as a build before the choice "Profile" left it:
    /// three entries of profile "Work", the middle one's `versions` a
    /// post-processing's whole request, longer than many pages, and no
    /// index of the profile; its ids.
    fn history_without_profile_index(dir: &Path) -> Vec<i64> {
        let history =
            HistoryManager::open(dir, Arc::new(RecordingSink::default()), limit()).unwrap();
        let mut ids = Vec::new();
        for (n, versions) in [
            ("1", "[]".to_string()),
            ("2", format!("[\"{}\"]", "V".repeat(200_000))),
            ("3", "[]".to_string()),
        ] {
            let entry = history
                .save_entry(
                    format!("handy-170000000{n}.opus"),
                    format!("dictation {n}"),
                    false,
                    None,
                    danywhere_core::history_entry::TranscribedWith::default(),
                )
                .unwrap();
            let conn = history.connection_for_a_test().unwrap();
            conn.execute(
                "UPDATE transcription_history SET versions = ?1, \
                 dictation_profile = '{\"id\":\"profile_1795300000001\",\"name\":\"Work\"}' \
                 WHERE id = ?2",
                rusqlite::params![versions, entry.id],
            )
            .unwrap();
            ids.push(entry.id);
        }
        let conn = history.connection_for_a_test().unwrap();
        conn.execute_batch("DROP INDEX IF EXISTS transcription_history_by_profile")
            .unwrap();
        ids
    }

    /// Breaks the chain of overflow pages that hold the long `versions`:
    /// the first page of nothing but its `V`s points past the file's end.
    fn break_an_overflow_page(db: &Path) {
        let mut bytes = fs::read(db).unwrap();
        let page_size = Connection::open(db)
            .unwrap()
            .pragma_query_value(None, "page_size", |row| row.get::<_, i64>(0))
            .unwrap() as usize;
        let page = bytes
            .chunks(page_size)
            .position(|page| page.len() == page_size && page[4..].iter().all(|b| *b == b'V'))
            .expect("an overflow page of the long versions");
        bytes[page * page_size..page * page_size + 4]
            .copy_from_slice(&0x7fff_ffffu32.to_be_bytes());
        fs::write(db, bytes).unwrap();
    }

    #[test]
    fn a_damaged_entry_leaves_history_open_where_the_profile_index_cant_be_made() {
        let dir = tempfile::tempdir().unwrap();
        let ids = history_without_profile_index(dir.path());
        let db = dir.path().join("history.db");
        break_an_overflow_page(&db);

        let (history, start, notices) = recover(dir.path(), quick());

        assert_eq!(start, HistoryStart::Opened, "the same file, opened");
        assert_eq!(files_in(dir.path()), vec!["history.db", "recordings"]);
        assert_eq!(notices.take(), vec![], "nothing set aside");
        let conn = history.get_connection().unwrap();
        for id in [ids[0], ids[2]] {
            let entry = HistoryManager::entry_with_conn(&conn, id).expect("the others read");
            assert_eq!(entry.id, id);
        }
        let new = history
            .save_entry(
                "handy-1700000009.opus".to_string(),
                "a new dictation".to_string(),
                false,
                None,
                danywhere_core::history_entry::TranscribedWith::default(),
            )
            .expect("a new one is saved");
        assert!(HistoryManager::entry_with_conn(&conn, new.id).is_ok());
        // Without its index the choice reads the rows: the damaged one may
        // fail it, as an error and nothing worse.
        let _ = crate::history_query::history_profiles(&history);
        let _ = crate::history_query::search_count(
            &history,
            &danywhere_core::history_search::HistorySearchQuery {
                profile: Some(danywhere_core::history_search::ProfileFilter::Profile {
                    id: "profile_1795300000001".to_string(),
                }),
                ..Default::default()
            },
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_history_that_cant_be_written_opens_without_the_profile_index() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let ids = history_without_profile_index(dir.path());
        let db = dir.path().join("history.db");
        fs::set_permissions(&db, fs::Permissions::from_mode(0o400)).unwrap();

        let (history, start, notices) = recover(dir.path(), quick());

        fs::set_permissions(&db, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(start, HistoryStart::Opened);
        assert_eq!(notices.take(), vec![]);
        assert_eq!(entries(&history), 3);
        let conn = history.get_connection().unwrap();
        assert!(HistoryManager::entry_with_conn(&conn, ids[1]).is_ok());
        assert_eq!(
            crate::history_query::history_profiles(&history)
                .expect("read from the rows")
                .len(),
            1
        );
    }
}
