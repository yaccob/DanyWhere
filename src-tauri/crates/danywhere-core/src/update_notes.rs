//! What is new in the versions DanyWhere could update to, read before the
//! update from the file every release carries beside `latest.json`
//! ([`NOTES_URL`], `release-notes.json`): the notes of every version, newest
//! first, in every language there is.
//!
//! Here are the rules as values: how the file reads ([`read`]), the four
//! answers the window tells apart when it doesn't ([`NotesFailure`]), the
//! limits of a request ([`MAX_BYTES`], [`TIME_LIMIT`], [`redirect_allowed`]),
//! and that an answer is kept for the version it belongs to for a day at
//! most, so that opening the view twice asks once ([`NotesKept`]). Who asks the net is the port [`NotesSource`]:
//! `danywhere-llm`'s `update_notes` asks GitHub through the system's proxy,
//! without a cookie, a parameter or a word about the computer.
//!
//! Only the app's command asks, and the window calls it only after
//! `latest.json` named a newer version or the person asked; nothing here
//! asks by itself.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use specta::Type;
use tokio::sync::watch;

/// Where the newest release keeps its notes. GitHub redirects it to its
/// download host, as it does for `latest.json`.
pub const NOTES_URL: &str =
    "https://github.com/yaccob/DanyWhere/releases/latest/download/release-notes.json";

/// The host the address names, which a redirect may stay on.
pub const GITHUB_HOST: &str = "github.com";

/// The domain under which GitHub keeps its download hosts
/// (`objects.githubusercontent.com` before 2025,
/// `release-assets.githubusercontent.com` since): any host under it may take
/// a redirect, so that a host GitHub moves to later still gives the notes.
pub const DOWNLOAD_DOMAIN: &str = "githubusercontent.com";

/// The most a file of notes may hold, after any compression is undone,
/// whatever length it announces. The file holds every version since 0.1.4
/// in every language, some 250 KB at the end of 2026.
pub const MAX_BYTES: usize = 2 * 1024 * 1024;

/// How long the whole request may take, its redirects and its body
/// included.
pub const TIME_LIMIT: Duration = Duration::from_secs(20);

/// The `User-Agent` of the request: the app's name only, no version, system
/// or language.
pub const USER_AGENT: &str = "DanyWhere";

/// The format this build reads (`"schema": 1`); a file of any other is
/// [`NotesFailure::Unreadable`].
pub const SCHEMA: u64 = 1;

/// One version's notes as the file has them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct VersionNotes {
    /// Such as `0.10.1`.
    pub version: String,
    /// The release's day, `2026-12-16`; empty where the file names none.
    #[serde(default)]
    pub date: String,
    /// The notes in Markdown by language (`en`, `de`, …).
    pub notes: BTreeMap<String, String>,
}

/// Why there are no notes to show. Installing goes on without them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum NotesFailure {
    /// No answer, an error status other than 404, the time limit passed,
    /// a redirect to a host not GitHub's, or a page of something in between
    /// (a captive portal's sign-in) in the file's place.
    Unreachable,
    /// The release has no file of notes (404): the usual case while a
    /// release doesn't carry one yet.
    Missing,
    /// An answer that isn't a file of notes of a format this build knows.
    Unreadable,
    /// More than [`MAX_BYTES`], announced or sent.
    TooLarge,
}

/// The file as it is written; a field not named here is skipped.
#[derive(Deserialize)]
struct File {
    schema: serde_json::Value,
    versions: serde_json::Value,
}

/// Reads a file of notes: the versions as it lists them, newest first.
///
/// More than [`MAX_BYTES`] is [`NotesFailure::TooLarge`]; a page in HTML,
/// which only something in between answers with, is
/// [`NotesFailure::Unreachable`]; anything else that isn't a file of
/// [`SCHEMA`] whose every version names its version and its notes is
/// [`NotesFailure::Unreadable`].
pub fn read(bytes: &[u8]) -> Result<Vec<VersionNotes>, NotesFailure> {
    if bytes.len() > MAX_BYTES {
        return Err(NotesFailure::TooLarge);
    }
    if looks_like_a_page(bytes) {
        return Err(NotesFailure::Unreachable);
    }
    let file: File = serde_json::from_slice(bytes).map_err(|_| NotesFailure::Unreadable)?;
    if file.schema.as_u64() != Some(SCHEMA) {
        return Err(NotesFailure::Unreadable);
    }
    let versions: Vec<VersionNotes> =
        serde_json::from_value(file.versions).map_err(|_| NotesFailure::Unreadable)?;
    if versions.iter().any(|entry| entry.version.trim().is_empty()) {
        return Err(NotesFailure::Unreadable);
    }
    Ok(versions)
}

/// Whether an answer is a page in HTML rather than JSON: its first character
/// past white space and a byte order mark is `<`.
pub fn looks_like_a_page(bytes: &[u8]) -> bool {
    let text = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    text.iter()
        .find(|byte| !byte.is_ascii_whitespace())
        .is_some_and(|byte| *byte == b'<')
}

/// Whether a `Content-Type` is a page's (`text/html`, `application/xhtml+xml`).
pub fn is_page_type(content_type: &str) -> bool {
    let essence = content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    essence == "text/html" || essence == "application/xhtml+xml"
}

/// Whether a request for the notes may follow a redirect to
/// `scheme://host:port`: over https on its own port (443 or none named), to
/// [`GITHUB_HOST`] or a host under [`DOWNLOAD_DOMAIN`]; anywhere else is
/// refused.
pub fn redirect_allowed(scheme: &str, host: &str, port: Option<u16>) -> bool {
    if !scheme.eq_ignore_ascii_case("https") || !matches!(port, None | Some(443)) {
        return false;
    }
    let host = host.to_ascii_lowercase();
    if host == GITHUB_HOST {
        return true;
    }
    host.strip_suffix(DOWNLOAD_DOMAIN)
        .and_then(|label| label.strip_suffix('.'))
        .is_some_and(|label| !label.is_empty() && !label.starts_with('.'))
}

/// How long kept notes stand for their version: notes corrected after a
/// release reach an app that runs for weeks the next day.
pub const KEEP_FOR: Duration = Duration::from_secs(24 * 60 * 60);

/// Now, on the monotonic clock and on the computer's. Kept notes are judged
/// on both, whichever says the day is over first: the monotonic clock
/// doesn't count a sleep on macOS and Linux, the computer's may be set.
pub trait NotesClock: Send + Sync {
    fn now(&self) -> (Instant, SystemTime);
}

/// The system's two clocks.
pub struct SystemClocks;

impl NotesClock for SystemClocks {
    fn now(&self) -> (Instant, SystemTime) {
        (Instant::now(), SystemTime::now())
    }
}

/// Who fetches the file: the bytes of the answer, at most [`MAX_BYTES`], or
/// why there are none.
pub trait NotesSource: Send + Sync {
    fn fetch(&self) -> impl std::future::Future<Output = Result<Vec<u8>, NotesFailure>> + Send;
}

/// What a fetch came to, as every look that waited for it gets it.
type Outcome = Result<Arc<Vec<VersionNotes>>, NotesFailure>;

/// The notes asked for last, kept for the version `latest.json` named then
/// and for [`KEEP_FOR`] at most: asked again for that version within that
/// time, they come from here; asked for another, or later, the net is asked
/// once more and they replace them. A look while a fetch for the same
/// version runs waits for it and gets what it gets, a failure too, so two
/// looks at once ask once and wait once. A failure isn't kept, so the next
/// look after it tries again; nor is a file that doesn't list the version
/// asked for yet (GitHub's newest release may still be the one before), so
/// that the next look finds the new one.
pub struct NotesKept {
    clock: Box<dyn NotesClock>,
    state: std::sync::Mutex<State>,
}

#[derive(Default)]
struct State {
    kept: Option<Kept>,
    running: Option<Running>,
    /// The number of the last fetch begun.
    fetches: u64,
}

struct Kept {
    version: String,
    notes: Arc<Vec<VersionNotes>>,
    at: (Instant, SystemTime),
}

/// The fetch under way: its version and where its outcome will be.
struct Running {
    version: String,
    number: u64,
    outcome: watch::Receiver<Option<Outcome>>,
}

impl Default for NotesKept {
    fn default() -> Self {
        Self::with_clock(SystemClocks)
    }
}

/// What a look does, decided under the lock.
enum Step {
    Kept(Arc<Vec<VersionNotes>>),
    Wait(watch::Receiver<Option<Outcome>>),
    Fetch(u64, watch::Sender<Option<Outcome>>),
}

impl NotesKept {
    pub fn new() -> Self {
        Self::default()
    }

    /// Kept notes judged by `clock`; tests set it.
    pub fn with_clock(clock: impl NotesClock + 'static) -> Self {
        Self {
            clock: Box::new(clock),
            state: std::sync::Mutex::new(State::default()),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The notes for `version`, the newest `latest.json` named: kept ones,
    /// those of the fetch under way for it, else what `source` fetches.
    pub async fn notes_for(&self, version: &str, source: &impl NotesSource) -> Outcome {
        loop {
            match self.step(version) {
                Step::Kept(notes) => return Ok(notes),
                Step::Wait(mut outcome) => {
                    // A fetch given up (its look dropped) leaves no outcome;
                    // the look then decides again.
                    if let Ok(done) = outcome.wait_for(Option::is_some).await {
                        if let Some(outcome) = done.as_ref() {
                            return outcome.clone();
                        }
                    }
                }
                Step::Fetch(number, sender) => {
                    let ended = Ended { kept: self, number };
                    let outcome = match source.fetch().await {
                        Ok(bytes) => read(&bytes).map(Arc::new),
                        Err(failure) => Err(failure),
                    };
                    self.settle(version, number, &outcome);
                    drop(ended);
                    let _ = sender.send(Some(outcome.clone()));
                    return outcome;
                }
            }
        }
    }

    fn step(&self, version: &str) -> Step {
        let now = self.clock.now();
        let mut state = self.state();
        if let Some(kept) = state.kept.as_ref() {
            if kept.version == version && within_a_day(kept.at, now) {
                return Step::Kept(Arc::clone(&kept.notes));
            }
        }
        if let Some(running) = state.running.as_ref() {
            if running.version == version {
                return Step::Wait(running.outcome.clone());
            }
        }
        state.fetches += 1;
        let number = state.fetches;
        let (sender, outcome) = watch::channel(None);
        state.running = Some(Running {
            version: version.to_string(),
            number,
            outcome,
        });
        Step::Fetch(number, sender)
    }

    /// Keeps what fetch `number` brought where it lists `version`.
    fn settle(&self, version: &str, number: u64, outcome: &Outcome) {
        let at = self.clock.now();
        let mut state = self.state();
        if let Ok(notes) = outcome {
            if notes.iter().any(|entry| entry.version == version) {
                state.kept = Some(Kept {
                    version: version.to_string(),
                    notes: Arc::clone(notes),
                    at,
                });
            }
        }
        end_running(&mut state, number);
    }
}

fn end_running(state: &mut State, number: u64) {
    if state
        .running
        .as_ref()
        .is_some_and(|running| running.number == number)
    {
        state.running = None;
    }
}

/// Ends a fetch's turn however its look ends, given up halfway too.
struct Ended<'a> {
    kept: &'a NotesKept,
    number: u64,
}

impl Drop for Ended<'_> {
    fn drop(&mut self) {
        end_running(&mut self.kept.state(), self.number);
    }
}

/// Whether notes kept `at` still stand `now`: less than [`KEEP_FOR`] on the
/// monotonic clock, and less than that either way on the computer's.
fn within_a_day(at: (Instant, SystemTime), now: (Instant, SystemTime)) -> bool {
    let monotonic = now.0.saturating_duration_since(at.0);
    let wall = now
        .1
        .duration_since(at.1)
        .unwrap_or_else(|earlier| earlier.duration());
    monotonic < KEEP_FOR && wall < KEEP_FOR
}

#[cfg(test)]
mod tests;
