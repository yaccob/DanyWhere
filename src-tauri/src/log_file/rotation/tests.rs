use super::*;
use chrono::TimeZone;
use std::fs;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

const SMALL: Limits = Limits {
    file_bytes: 1_000,
    files: 4,
};

/// A clock that starts at 2026-12-15 10:00:00 UTC and moves on only when a
/// test says so.
#[derive(Clone)]
struct Clock(Arc<AtomicI64>);

impl Clock {
    fn new() -> Self {
        Clock(Arc::new(AtomicI64::new(
            Utc.with_ymd_and_hms(2026, 12, 15, 10, 0, 0)
                .unwrap()
                .timestamp(),
        )))
    }

    fn advance(&self, seconds: i64) {
        self.0.fetch_add(seconds, Ordering::SeqCst);
    }

    fn now(&self) -> Box<dyn Fn() -> DateTime<Utc> + Send> {
        let at = self.0.clone();
        Box::new(move || {
            Utc.timestamp_opt(at.load(Ordering::SeqCst), 0)
                .single()
                .unwrap()
        })
    }
}

/// Writes one record as fern does: the line, its separator, then a flush.
fn log_line(files: &mut LogFiles, line: &str) {
    writeln!(files, "{line}").unwrap();
    files.flush().unwrap();
}

/// The folder's files, by name, with their contents.
fn files_in(dir: &Path) -> Vec<(String, String)> {
    let mut files: Vec<(String, String)> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            (
                entry.file_name().to_string_lossy().into_owned(),
                fs::read_to_string(entry.path()).unwrap(),
            )
        })
        .collect();
    files.sort();
    files
}

/// The numbers of the lines `line 0042 …` in a text.
fn numbers_in(text: &str) -> Vec<u32> {
    text.lines()
        .filter_map(|line| line.strip_prefix("line ")?.get(..4)?.parse().ok())
        .collect()
}

fn line(number: u32) -> String {
    format!("line {number:04} {}", "x".repeat(40))
}

#[test]
fn the_limit_is_ten_files_of_two_megabytes() {
    assert_eq!(LIMITS.file_bytes, 2_000_000);
    assert_eq!(LIMITS.files, 10);
}

#[test]
fn filling_beyond_the_limit_keeps_the_newest_lines_within_it() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Clock::new();
    let mut files = LogFiles::open(dir.path(), SMALL, clock.now());
    for number in 0..400 {
        log_line(&mut files, &line(number));
        clock.advance(1);
    }

    let found = files_in(dir.path());
    assert_eq!(found.len(), SMALL.files, "{:?}", names(&found));
    let total: usize = found.iter().map(|(_, text)| text.len()).sum();
    assert!(total as u64 <= SMALL.file_bytes * SMALL.files as u64);
    for (name, text) in &found {
        assert!(
            text.len() as u64 <= SMALL.file_bytes,
            "{name}: {}",
            text.len()
        );
    }

    // The newest line is in the file of the usual name.
    let (newest_name, newest) = found.iter().find(|(n, _)| n == "danywhere.log").unwrap();
    assert_eq!(newest_name, "danywhere.log");
    assert_eq!(numbers_in(newest).last(), Some(&399));

    // The other files' names sort as their lines run, and nothing is
    // missing between the oldest kept line and the newest.
    let mut archives: Vec<&(String, String)> =
        found.iter().filter(|(n, _)| n != "danywhere.log").collect();
    archives.sort_by_key(|(name, _)| archive_order(name).unwrap());
    let in_order: Vec<u32> = archives
        .iter()
        .map(|(_, text)| text.as_str())
        .chain(std::iter::once(newest.as_str()))
        .flat_map(numbers_in)
        .collect();
    let first = in_order[0];
    assert_eq!(in_order, (first..400).collect::<Vec<_>>());
    assert!(first > 0, "the oldest lines go");
}

#[test]
fn the_older_files_are_named_after_the_time_they_ended() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Clock::new();
    let mut files = LogFiles::open(dir.path(), SMALL, clock.now());
    for number in 0..15 {
        log_line(&mut files, &line(number));
    }
    clock.advance(3_723);
    for number in 15..25 {
        log_line(&mut files, &line(number));
    }

    assert_eq!(
        names(&files_in(dir.path())),
        ["danywhere.log", "danywhere_2026-12-15_11-02-03.log"]
    );
}

#[test]
fn a_record_larger_than_a_file_is_cut_to_the_file_size() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Clock::new();
    let mut files = LogFiles::open(dir.path(), SMALL, clock.now());
    log_line(&mut files, "short");
    log_line(&mut files, &"y".repeat(5_000));

    for (name, text) in files_in(dir.path()) {
        assert!(
            text.len() as u64 <= SMALL.file_bytes,
            "{name}: {}",
            text.len()
        );
    }
    let newest = fs::read_to_string(dir.path().join("danywhere.log")).unwrap();
    assert!(newest.starts_with("yyy") && newest.ends_with('\n'));
}

#[test]
fn the_log_of_an_earlier_version_goes_on_being_written() {
    let dir = tempfile::tempdir().unwrap();
    let earlier = "an earlier line\n".repeat(30_000); // 480 kB
    fs::write(dir.path().join("danywhere.log"), &earlier).unwrap();

    let mut files = LogFiles::open(dir.path(), LIMITS, Clock::new().now());
    log_line(&mut files, "the first line after the update");

    assert_eq!(
        files_in(dir.path()),
        [(
            "danywhere.log".to_string(),
            format!("{earlier}the first line after the update\n")
        )]
    );
}

#[test]
fn a_full_log_at_start_becomes_the_newest_older_file() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("danywhere.log"), "z".repeat(1_000)).unwrap();

    let mut files = LogFiles::open(dir.path(), SMALL, Clock::new().now());
    log_line(&mut files, "after the start");

    assert_eq!(
        files_in(dir.path()),
        [
            ("danywhere.log".to_string(), "after the start\n".to_string()),
            (
                "danywhere_2026-12-15_10-00-00.log".to_string(),
                "z".repeat(1_000)
            ),
        ]
    );
}

#[test]
fn a_start_with_ten_full_files_and_more_keeps_the_newest_ten() {
    let dir = tempfile::tempdir().unwrap();
    let full = "f".repeat(LIMITS.file_bytes as usize);
    fs::write(dir.path().join("danywhere.log"), &full).unwrap();
    // Eleven older files, as a build with a larger limit could leave.
    for hour in 0..11 {
        fs::write(
            dir.path()
                .join(format!("danywhere_2026-12-14_{hour:02}-00-00.log")),
            format!("{hour}"),
        )
        .unwrap();
    }

    let clock = Clock::new();
    let mut files = LogFiles::open(dir.path(), LIMITS, clock.now());
    log_line(&mut files, "started");

    let found = names(&files_in(dir.path()));
    assert_eq!(found.len(), 10, "{found:?}");
    assert_eq!(found[0], "danywhere.log");
    assert_eq!(found[1], "danywhere_2026-12-14_03-00-00.log");
    assert_eq!(found[9], "danywhere_2026-12-15_10-00-00.log");
    assert_eq!(
        fs::read_to_string(dir.path().join("danywhere_2026-12-15_10-00-00.log")).unwrap(),
        full
    );
}

#[test]
fn files_of_other_names_in_the_folder_stay() {
    let dir = tempfile::tempdir().unwrap();
    let others = [
        "handy.log",
        "danywhere-llm-host.log",
        "danywhere_notes.log",
        "danywhere_2026-12-14_00-00-00.log.bak",
    ];
    for other in others {
        fs::write(dir.path().join(other), "keep me").unwrap();
    }

    let clock = Clock::new();
    let mut files = LogFiles::open(dir.path(), SMALL, clock.now());
    for number in 0..200 {
        log_line(&mut files, &line(number));
        clock.advance(1);
    }

    let found = files_in(dir.path());
    for other in others {
        assert!(
            found
                .iter()
                .any(|(name, text)| name == other && text == "keep me"),
            "{other} went"
        );
    }
    assert_eq!(found.len(), others.len() + SMALL.files);
}

#[test]
fn two_starts_in_the_same_second_lose_no_file() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Clock::new();
    fs::write(dir.path().join("danywhere.log"), "a".repeat(1_000)).unwrap();
    {
        let mut files = LogFiles::open(dir.path(), SMALL, clock.now());
        log_line(&mut files, &"b".repeat(999));
    }
    let mut files = LogFiles::open(dir.path(), SMALL, clock.now());
    log_line(&mut files, "c");

    assert_eq!(
        files_in(dir.path()),
        [
            ("danywhere.log".to_string(), "c\n".to_string()),
            (
                "danywhere_2026-12-15_10-00-00.log".to_string(),
                "a".repeat(1_000)
            ),
            (
                "danywhere_2026-12-15_10-00-00_2.log".to_string(),
                format!("{}\n", "b".repeat(999))
            ),
        ]
    );
}

#[test]
fn many_files_in_one_second_keep_their_order() {
    let dir = tempfile::tempdir().unwrap();
    let mut files = LogFiles::open(dir.path(), SMALL, Clock::new().now());
    for number in 0..80 {
        log_line(&mut files, &line(number));
    }

    let found = files_in(dir.path());
    let mut archives: Vec<&(String, String)> =
        found.iter().filter(|(n, _)| n != "danywhere.log").collect();
    archives.sort_by_key(|(name, _)| archive_order(name).unwrap());
    let numbers: Vec<u32> = archives.iter().flat_map(|(_, t)| numbers_in(t)).collect();
    assert!(
        numbers.windows(2).all(|pair| pair[1] == pair[0] + 1),
        "{numbers:?}"
    );
    assert!(
        archives
            .iter()
            .any(|(name, _)| name == "danywhere_2026-12-15_10-00-00_3.log"),
        "{:?}",
        names(&found)
    );
}

#[test]
fn a_clock_set_back_keeps_the_newer_file_last() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Clock::new();
    fs::write(
        dir.path().join("danywhere_2026-12-16_00-00-00.log"),
        "later",
    )
    .unwrap();
    fs::write(dir.path().join("danywhere.log"), "n".repeat(1_000)).unwrap();

    let _files = LogFiles::open(dir.path(), SMALL, clock.now());

    let mut archives: Vec<String> = names(&files_in(dir.path()))
        .into_iter()
        .filter(|name| name != "danywhere.log")
        .collect();
    archives.sort_by_key(|name| archive_order(name).unwrap());
    let newest = archives.last().unwrap();
    assert_eq!(
        fs::read_to_string(dir.path().join(newest)).unwrap(),
        "n".repeat(1_000)
    );
}

#[test]
fn a_folder_that_cannot_be_made_drops_the_lines_and_the_app_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    // A file where the folder should be: no user, root included, can
    // create the folder or a file in it.
    let blocked = dir.path().join("logs");
    fs::write(&blocked, "not a folder").unwrap();

    let clock = Clock::new();
    let mut files = LogFiles::open(&blocked, SMALL, clock.now());
    log_line(&mut files, "lost");
    assert_eq!(fs::read_to_string(&blocked).unwrap(), "not a folder");

    // Once the folder can be made, the log begins again.
    fs::remove_file(&blocked).unwrap();
    log_line(&mut files, "still lost: too soon to try again");
    clock.advance(RETRY_AFTER_SECONDS);
    log_line(&mut files, "found");
    assert_eq!(
        files_in(&blocked),
        [("danywhere.log".to_string(), "found\n".to_string())]
    );
}

#[cfg(unix)]
#[test]
fn a_folder_without_write_access_drops_the_lines() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let dir = tempfile::tempdir().unwrap();
    let logs = dir.path().join("logs");
    fs::create_dir(&logs).unwrap();
    fs::set_permissions(&logs, fs::Permissions::from_mode(0o500)).unwrap();

    let mut files = LogFiles::open(&logs, SMALL, Clock::new().now());
    log_line(&mut files, "lost");

    fs::set_permissions(&logs, fs::Permissions::from_mode(0o700)).unwrap();
    // Root writes anyway, so this holds for other users only.
    if fs::metadata(dir.path()).unwrap().uid() != 0 {
        assert!(files_in(&logs).is_empty());
    }
}

#[cfg(unix)]
#[test]
fn every_log_file_is_for_the_user_only() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let mode = |name: &str| {
        fs::metadata(dir.path().join(name))
            .unwrap()
            .permissions()
            .mode()
            & 0o777
    };
    // As the plugin left them: readable by everybody.
    for name in ["danywhere.log", "danywhere_2026-12-14_00-00-00.log"] {
        fs::write(dir.path().join(name), "earlier").unwrap();
        fs::set_permissions(dir.path().join(name), fs::Permissions::from_mode(0o644)).unwrap();
    }

    let clock = Clock::new();
    let mut files = LogFiles::open(dir.path(), SMALL, clock.now());
    for number in 0..30 {
        log_line(&mut files, &line(number));
    }

    let found = names(&files_in(dir.path()));
    assert_eq!(found.len(), 3, "{found:?}");
    for name in &found {
        assert_eq!(mode(name), 0o600, "{name}");
    }
}

#[test]
fn a_new_folder_is_for_the_user_only() {
    let dir = tempfile::tempdir().unwrap();
    let logs = dir.path().join("deeper").join("logs");
    let mut files = LogFiles::open(&logs, SMALL, Clock::new().now());
    log_line(&mut files, "first");
    assert_eq!(files_in(&logs).len(), 1);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&logs).unwrap().permissions().mode() & 0o777,
            0o700
        );
    }
}

#[test]
fn archive_names_are_read_only_in_their_own_form() {
    assert!(archive_order("danywhere_2026-12-15_10-00-00.log").is_some());
    assert!(archive_order("danywhere_2026-12-15_10-00-00_2.log").is_some());
    assert!(
        archive_order("danywhere_2026-12-15_10-00-00.log")
            < archive_order("danywhere_2026-12-15_10-00-00_2.log")
    );
    assert!(
        archive_order("danywhere_2026-12-15_10-00-00_9.log")
            < archive_order("danywhere_2026-12-15_10-00-00_10.log")
    );
    for other in [
        "danywhere.log",
        "danywhere_2026-12-15_10-00-00_1.log",
        "danywhere_2026-12-15_10-00-00_02.log",
        "danywhere_2026-12-15_10-00-00.log.bak",
        "danywhere_2026-13-15_10-00-00.log",
        "handy_2026-12-15_10-00-00.log",
        "danywhere_today.log",
    ] {
        assert_eq!(archive_order(other), None, "{other}");
    }
}

fn names(found: &[(String, String)]) -> Vec<String> {
    found.iter().map(|(name, _)| name.clone()).collect()
}
