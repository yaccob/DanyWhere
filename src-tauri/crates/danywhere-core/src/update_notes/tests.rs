use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

const GOOD: &str = r#"{"schema":1,"versions":[
  {"version":"0.10.1","date":"2026-12-16","notes":{"en":"New","de":"Neu"}},
  {"version":"0.10.0","date":"2026-12-01","notes":{"en":"Older"}}
]}"#;

#[test]
fn a_good_file_reads_newest_first() {
    let versions = read(GOOD.as_bytes()).unwrap();
    assert_eq!(versions.len(), 2);
    assert_eq!(versions[0].version, "0.10.1");
    assert_eq!(versions[0].date, "2026-12-16");
    assert_eq!(versions[0].notes["de"], "Neu");
    assert_eq!(versions[1].version, "0.10.0");
    assert_eq!(versions[1].notes.len(), 1);
}

#[test]
fn an_unknown_field_is_skipped() {
    let file = r#"{"schema":1,"generated":"x","versions":[
      {"version":"0.10.1","date":"2026-12-16","notes":{"en":"New"},"tag":"v0.10.1"}]}"#;
    let versions = read(file.as_bytes()).unwrap();
    assert_eq!(versions[0].version, "0.10.1");
}

#[test]
fn a_version_without_a_date_reads_with_an_empty_one() {
    let file = r#"{"schema":1,"versions":[{"version":"0.10.1","notes":{"en":"New"}}]}"#;
    assert_eq!(read(file.as_bytes()).unwrap()[0].date, "");
}

#[test]
fn an_unknown_schema_is_unreadable() {
    for schema in ["2", "0", "\"1\"", "1.5", "null"] {
        let file = format!(r#"{{"schema":{schema},"versions":[]}}"#);
        assert_eq!(
            read(file.as_bytes()),
            Err(NotesFailure::Unreadable),
            "{schema}"
        );
    }
    let file = r#"{"versions":[]}"#;
    assert_eq!(read(file.as_bytes()), Err(NotesFailure::Unreadable));
}

#[test]
fn a_broken_file_is_unreadable() {
    for file in [
        "",
        "{",
        "[]",
        r#"{"schema":1}"#,
        r#"{"schema":1,"versions":{}}"#,
        r#"{"schema":1,"versions":[{"notes":{"en":"x"}}]}"#,
        r#"{"schema":1,"versions":[{"version":"","notes":{"en":"x"}}]}"#,
        r#"{"schema":1,"versions":[{"version":"0.1.0"}]}"#,
        r#"{"schema":1,"versions":[{"version":"0.1.0","notes":{"en":3}}]}"#,
        "\u{fffd}\u{fffd}",
    ] {
        assert_eq!(
            read(file.as_bytes()),
            Err(NotesFailure::Unreadable),
            "{file}"
        );
    }
}

#[test]
fn a_page_in_the_files_place_is_something_in_between() {
    for page in [
        "<!DOCTYPE html><html><body>Sign in to the hotel's Wi-Fi</body></html>",
        "\n  <html>",
        "\u{feff}<html>",
    ] {
        assert_eq!(
            read(page.as_bytes()),
            Err(NotesFailure::Unreachable),
            "{page}"
        );
    }
    assert!(is_page_type("text/html; charset=utf-8"));
    assert!(is_page_type("Text/HTML"));
    assert!(!is_page_type("application/octet-stream"));
    assert!(!is_page_type("application/json"));
}

#[test]
fn more_than_two_mb_is_too_large() {
    let mut file = GOOD.as_bytes().to_vec();
    file.resize(MAX_BYTES + 1, b' ');
    assert_eq!(read(&file), Err(NotesFailure::TooLarge));
    file.truncate(MAX_BYTES);
    assert!(read(&file).is_ok());
}

/// A source that counts its fetches and answers what it was given.
struct Counted {
    answer: Result<Vec<u8>, NotesFailure>,
    fetches: AtomicUsize,
}

impl Counted {
    fn answering(answer: Result<&str, NotesFailure>) -> Self {
        Self {
            answer: answer.map(|text| text.as_bytes().to_vec()),
            fetches: AtomicUsize::new(0),
        }
    }

    fn fetches(&self) -> usize {
        self.fetches.load(Ordering::SeqCst)
    }
}

impl NotesSource for Counted {
    async fn fetch(&self) -> Result<Vec<u8>, NotesFailure> {
        self.fetches.fetch_add(1, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(20)).await;
        self.answer.clone()
    }
}

#[tokio::test]
async fn opening_the_view_twice_asks_once() {
    let kept = NotesKept::new();
    let source = Counted::answering(Ok(GOOD));
    let first = kept.notes_for("0.10.1", &source).await.unwrap();
    let second = kept.notes_for("0.10.1", &source).await.unwrap();
    assert_eq!(first, second);
    assert_eq!(source.fetches(), 1);
}

#[tokio::test]
async fn two_looks_at_once_ask_once() {
    let kept = NotesKept::new();
    let source = Counted::answering(Ok(GOOD));
    let (first, second) = tokio::join!(
        kept.notes_for("0.10.1", &source),
        kept.notes_for("0.10.1", &source)
    );
    assert!(first.is_ok() && second.is_ok());
    assert_eq!(source.fetches(), 1);
}

#[tokio::test]
async fn another_version_asks_again() {
    let kept = NotesKept::new();
    let source = Counted::answering(Ok(GOOD));
    kept.notes_for("0.10.0", &source).await.unwrap();
    kept.notes_for("0.10.1", &source).await.unwrap();
    kept.notes_for("0.10.1", &source).await.unwrap();
    assert_eq!(source.fetches(), 2);
}

#[tokio::test]
async fn a_failure_is_not_kept() {
    let kept = NotesKept::new();
    let failing = Counted::answering(Err(NotesFailure::Unreachable));
    assert_eq!(
        kept.notes_for("0.10.1", &failing).await,
        Err(NotesFailure::Unreachable)
    );
    assert_eq!(
        kept.notes_for("0.10.1", &failing).await,
        Err(NotesFailure::Unreachable)
    );
    assert_eq!(failing.fetches(), 2);
    let broken = Counted::answering(Ok("{"));
    assert_eq!(
        kept.notes_for("0.10.1", &broken).await,
        Err(NotesFailure::Unreadable)
    );
    let good = Counted::answering(Ok(GOOD));
    assert!(kept.notes_for("0.10.1", &good).await.is_ok());
}

#[tokio::test]
async fn a_file_without_the_version_asked_for_is_shown_but_not_kept() {
    let kept = NotesKept::new();
    let source = Counted::answering(Ok(GOOD));
    let notes = kept.notes_for("0.10.2", &source).await.unwrap();
    assert_eq!(notes[0].version, "0.10.1");
    kept.notes_for("0.10.2", &source).await.unwrap();
    assert_eq!(source.fetches(), 2);
}

#[tokio::test]
async fn two_looks_at_once_share_a_failure() {
    let kept = NotesKept::new();
    let failing = Counted::answering(Err(NotesFailure::Unreachable));
    let (first, second) = tokio::join!(
        kept.notes_for("0.10.1", &failing),
        kept.notes_for("0.10.1", &failing)
    );
    assert_eq!(first, Err(NotesFailure::Unreachable));
    assert_eq!(second, Err(NotesFailure::Unreachable));
    assert_eq!(failing.fetches(), 1);
    // Once that fetch is over, the next look asks again.
    let _ = kept.notes_for("0.10.1", &failing).await;
    assert_eq!(failing.fetches(), 2);
}

#[tokio::test]
async fn a_look_that_waits_gets_the_unreadable_answer_too() {
    let kept = NotesKept::new();
    let broken = Counted::answering(Ok("{"));
    let (first, second, third) = tokio::join!(
        kept.notes_for("0.10.1", &broken),
        kept.notes_for("0.10.1", &broken),
        kept.notes_for("0.10.1", &broken)
    );
    assert_eq!(first, Err(NotesFailure::Unreadable));
    assert_eq!(second, first);
    assert_eq!(third, first);
    assert_eq!(broken.fetches(), 1);
}

#[tokio::test]
async fn a_look_for_another_version_does_not_wait_for_the_first() {
    let kept = NotesKept::new();
    let source = Counted::answering(Ok(GOOD));
    let (first, second) = tokio::join!(
        kept.notes_for("0.10.1", &source),
        kept.notes_for("0.10.0", &source)
    );
    assert!(first.is_ok() && second.is_ok());
    assert_eq!(source.fetches(), 2);
}

#[tokio::test]
async fn a_look_given_up_leaves_the_next_one_to_ask() {
    let kept = Arc::new(NotesKept::new());
    let source = Arc::new(Counted::answering(Ok(GOOD)));
    let given_up = {
        let (kept, source) = (Arc::clone(&kept), Arc::clone(&source));
        tokio::spawn(async move { kept.notes_for("0.10.1", source.as_ref()).await })
    };
    tokio::time::sleep(Duration::from_millis(5)).await;
    given_up.abort();
    let _ = given_up.await;
    assert!(kept.notes_for("0.10.1", source.as_ref()).await.is_ok());
    assert_eq!(source.fetches(), 2);
}

/// A clock the test sets: the monotonic one and the computer's.
#[derive(Clone)]
struct SetClock(Arc<std::sync::Mutex<(std::time::Instant, std::time::SystemTime)>>);

impl SetClock {
    fn new() -> Self {
        Self(Arc::new(std::sync::Mutex::new((
            std::time::Instant::now(),
            std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_797_000_000),
        ))))
    }

    fn pass(&self, monotonic: Duration, wall: Duration) {
        let mut now = self.0.lock().unwrap();
        now.0 += monotonic;
        now.1 += wall;
    }

    fn set_back(&self, wall: Duration) {
        self.0.lock().unwrap().1 -= wall;
    }
}

impl NotesClock for SetClock {
    fn now(&self) -> (std::time::Instant, std::time::SystemTime) {
        *self.0.lock().unwrap()
    }
}

const HOUR: Duration = Duration::from_secs(60 * 60);

#[tokio::test]
async fn kept_notes_stand_for_a_day_at_most() {
    let clock = SetClock::new();
    let kept = NotesKept::with_clock(clock.clone());
    let source = Counted::answering(Ok(GOOD));
    kept.notes_for("0.10.1", &source).await.unwrap();
    clock.pass(23 * HOUR, 23 * HOUR);
    kept.notes_for("0.10.1", &source).await.unwrap();
    assert_eq!(source.fetches(), 1, "within the day");
    clock.pass(HOUR, HOUR);
    kept.notes_for("0.10.1", &source).await.unwrap();
    assert_eq!(source.fetches(), 2, "a day after they came");
    // What came then stands for a day of its own.
    clock.pass(HOUR, HOUR);
    kept.notes_for("0.10.1", &source).await.unwrap();
    assert_eq!(source.fetches(), 2);
}

#[tokio::test]
async fn a_day_counts_on_the_computers_clock_too() {
    // The monotonic clock doesn't count a sleep on macOS and Linux: a laptop
    // closed for a week finds a week passed on the computer's clock alone.
    let clock = SetClock::new();
    let kept = NotesKept::with_clock(clock.clone());
    let source = Counted::answering(Ok(GOOD));
    kept.notes_for("0.10.1", &source).await.unwrap();
    clock.pass(Duration::from_secs(60), 7 * 24 * HOUR);
    kept.notes_for("0.10.1", &source).await.unwrap();
    assert_eq!(source.fetches(), 2);
}

#[tokio::test]
async fn a_clock_set_back_a_day_asks_again() {
    let clock = SetClock::new();
    let kept = NotesKept::with_clock(clock.clone());
    let source = Counted::answering(Ok(GOOD));
    kept.notes_for("0.10.1", &source).await.unwrap();
    clock.set_back(HOUR);
    kept.notes_for("0.10.1", &source).await.unwrap();
    assert_eq!(source.fetches(), 1, "an hour back is within the day");
    clock.set_back(24 * HOUR);
    kept.notes_for("0.10.1", &source).await.unwrap();
    assert_eq!(source.fetches(), 2);
}

#[test]
fn a_redirect_goes_to_github_and_its_download_hosts_alone() {
    for (scheme, host, port) in [
        ("https", "github.com", None),
        ("https", "GitHub.com", Some(443)),
        ("https", "objects.githubusercontent.com", None),
        ("https", "release-assets.githubusercontent.com", Some(443)),
        ("https", "a-new-host.githubusercontent.com", None),
        ("https", "Downloads.GitHubUserContent.com", None),
    ] {
        assert!(
            redirect_allowed(scheme, host, port),
            "{scheme}://{host}:{port:?}"
        );
    }
    for (scheme, host, port) in [
        ("http", "github.com", None),
        ("http", "objects.githubusercontent.com", None),
        ("https", "objects.githubusercontent.com", Some(8443)),
        ("https", "github.com", Some(80)),
        ("https", "githubusercontent.com", None),
        ("https", "githubusercontent.com.evil", None),
        ("https", "objects.githubusercontent.com.evil.example", None),
        ("https", "evilgithubusercontent.com", None),
        ("https", ".githubusercontent.com", None),
        ("https", "gist.github.com", None),
        ("https", "github.com.evil.example", None),
        ("https", "evil.example", None),
        ("https", "127.0.0.1", None),
        ("ftp", "github.com", None),
    ] {
        assert!(
            !redirect_allowed(scheme, host, port),
            "{scheme}://{host}:{port:?}"
        );
    }
}

#[test]
fn the_address_and_the_hosts_are_githubs() {
    assert!(NOTES_URL.starts_with("https://github.com/yaccob/DanyWhere/releases/latest/download/"));
    assert!(!NOTES_URL.contains('?'));
    assert!(!USER_AGENT
        .chars()
        .any(|c| c.is_ascii_digit() || c == '/' || c == '('));
}
