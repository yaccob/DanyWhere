use super::*;
use crate::input_method::app_caches::testing::{has_app_cache, write_app_cache};
use crate::input_method::platform::install::testing::FakeHost;
use crate::input_method::platform::paths::testing::fake_bundle;
use crate::input_method::platform::paths::{self, find_bundled};
use crate::input_method::platform::sources::testing::FakeSources;
use std::fs;
use std::time::SystemTime;

const APP: &str = "com.yaccob.danywhere";
const OURS: &str = "com.yaccob.danywhere.inputmethod.DanyWhere";
const GERMAN: &str = "com.apple.keylayout.German";
const FRENCH: &str = "com.apple.keylayout.French";
const NAME: &str = "DanyWhere Input.app";

/// The link, played by the test: logs what it was asked.
struct FakeLink {
    state: Mutex<LinkState>,
    /// Whom a caught key is told, as the real link tells it.
    listeners: Mutex<Option<Arc<Listeners>>>,
}

struct LinkState {
    connected: bool,
    active: Option<String>,
    /// A text field gets the input method this long into `wait_active`.
    active_after: Option<Duration>,
    /// Another application's text field, which reports once a waiter
    /// has seen the one that reported first (`wait_active_other_than`):
    /// the order of the round, without a race against the clock.
    reports_next: Option<String>,
    /// The sum of the waits the input method asked this link for, so a
    /// test checks how long it meant to wait, not how long the machine
    /// took.
    asked: Duration,
    answer: Result<InsertAnswer, LinkError>,
    /// As the real input method: an insert while no text field has it
    /// answers `no_client` (else `answer` comes regardless).
    no_client_without_field: bool,
    quit_disconnects: bool,
    /// Stage 2: what a release gets; `None`: no key caught.
    released: Option<Result<HeldAnswer, LinkError>>,
    /// Stage 2: the catch whose key is caught.
    caught: Option<u64>,
    /// Called once, with nothing of the link locked, as a waiter begins
    /// to wait for a text field: what happens meanwhile.
    while_waiting: Option<Box<dyn FnOnce() + Send>>,
    /// Stage 2: the id of the catch armed now, and how many were armed.
    armed: Option<u64>,
    catches: u64,
    log: Vec<String>,
}

impl FakeLink {
    fn new(connected: bool) -> Self {
        FakeLink {
            state: Mutex::new(LinkState {
                connected,
                active: connected.then(|| "com.apple.TextEdit".to_string()),
                active_after: None,
                reports_next: None,
                asked: Duration::ZERO,
                no_client_without_field: false,
                answer: Ok(InsertAnswer::Inserted {
                    client: Some("com.apple.TextEdit".into()),
                }),
                quit_disconnects: true,
                released: None,
                caught: None,
                while_waiting: None,
                armed: None,
                catches: 0,
                log: Vec::new(),
            }),
            listeners: Mutex::new(None),
        }
    }

    fn log(&self) -> Vec<String> {
        self.state.lock().unwrap().log.clone()
    }

    fn asked(&self) -> Duration {
        self.state.lock().unwrap().asked
    }

    fn answer_with(&self, answer: Result<InsertAnswer, LinkError>) {
        self.state.lock().unwrap().answer = answer;
    }

    /// A key was caught, for the catch armed now (a catch of its own where
    /// none is), and told; its release gets `answer`. As the real link, a
    /// catch whose key came is no longer armed.
    fn caught_then(&self, answer: Result<HeldAnswer, LinkError>) {
        {
            let mut state = self.state.lock().unwrap();
            state.released = Some(answer);
            let catch = match state.armed.take() {
                Some(armed) => armed,
                None => {
                    state.catches += 1;
                    state.catches
                }
            };
            state.caught = Some(catch);
        }
        let listeners = self.listeners.lock().unwrap().clone();
        if let Some(listeners) = listeners {
            (listeners.caught)(CatchKey { code: 36, mods: 0 });
        }
    }

    /// What happens once a waiter begins to wait for a text field.
    fn while_waiting(&self, then: impl FnOnce() + Send + 'static) {
        self.state.lock().unwrap().while_waiting = Some(Box::new(then));
    }

    fn run_while_waiting(&self) {
        let then = self.state.lock().unwrap().while_waiting.take();
        if let Some(then) = then {
            then();
        }
    }
}

fn shown(source: &Option<String>) -> String {
    source.clone().unwrap_or_else(|| "null".into())
}

impl ImLink for FakeLink {
    fn connected(&self) -> bool {
        self.state.lock().unwrap().connected
    }

    fn wait_connected(&self, timeout: Duration) -> bool {
        if self.connected() {
            return true;
        }
        self.state.lock().unwrap().asked += timeout;
        std::thread::sleep(timeout);
        false
    }

    fn wait_disconnected(&self, timeout: Duration) -> bool {
        if !self.connected() {
            return true;
        }
        std::thread::sleep(timeout);
        false
    }

    fn active_client(&self) -> Option<String> {
        self.state.lock().unwrap().active.clone()
    }

    fn wait_active(&self, timeout: Duration) -> bool {
        self.run_while_waiting();
        let after = {
            let mut state = self.state.lock().unwrap();
            state.log.push("wait for a text field".into());
            if state.active.is_some() {
                return true;
            }
            state.active_after
        };
        match after {
            Some(after) if after <= timeout => {
                std::thread::sleep(after);
                self.state.lock().unwrap().active = Some("com.apple.Notes".into());
                true
            }
            _ => {
                self.state.lock().unwrap().asked += timeout;
                std::thread::sleep(timeout);
                false
            }
        }
    }

    fn wait_active_other_than(&self, own: &str, timeout: Duration) -> bool {
        self.run_while_waiting();
        let started = Instant::now();
        {
            let mut state = self.state.lock().unwrap();
            state.log.push("wait for a text field".into());
            state.asked += timeout;
        }
        loop {
            {
                let mut state = self.state.lock().unwrap();
                if state.active.is_none()
                    && state
                        .active_after
                        .is_some_and(|after| started.elapsed() >= after)
                {
                    state.active = Some("com.apple.Notes".into());
                }
                if state.active.as_deref().is_some_and(|client| client != own) {
                    return true;
                }
                if let Some(next) = state.reports_next.take() {
                    state.active = Some(next);
                    continue;
                }
            }
            if started.elapsed() >= timeout {
                return false;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn set_layout(&self, source: Option<String>) {
        let mut state = self.state.lock().unwrap();
        state.log.push(format!("layout {}", shown(&source)));
    }

    fn set_restore(&self, source: Option<String>) {
        let mut state = self.state.lock().unwrap();
        state.log.push(format!("restore {}", shown(&source)));
    }

    fn insert(&self, text: &str, timeout: Duration) -> Result<InsertAnswer, LinkError> {
        let answer = {
            let mut state = self.state.lock().unwrap();
            state.log.push(format!("insert {text}"));
            if !state.connected {
                return Err(LinkError::NotConnected);
            }
            if state.no_client_without_field && state.active.is_none() {
                return Ok(InsertAnswer::NoClient);
            }
            state.answer.clone()
        };
        if answer == Err(LinkError::Timeout) {
            self.state.lock().unwrap().asked += timeout;
            std::thread::sleep(timeout);
        }
        answer
    }

    fn catch(&self, keys: &[CatchKey], hold_ms: u64) -> Option<u64> {
        let mut state = self.state.lock().unwrap();
        state
            .log
            .push(format!("catch {} key(s) for {hold_ms} ms", keys.len()));
        state.released = None;
        state.catches += 1;
        state.armed = (!keys.is_empty()).then_some(state.catches);
        state.armed
    }

    fn armed(&self) -> Option<u64> {
        self.state.lock().unwrap().armed
    }

    fn holds_a_key(&self) -> bool {
        self.state.lock().unwrap().released.is_some()
    }

    fn caught(&self) -> Option<u64> {
        let state = self.state.lock().unwrap();
        state.released.as_ref().and(state.caught)
    }

    fn release(
        &self,
        catch: u64,
        text: &str,
        _timeout: Duration,
    ) -> Option<Result<HeldAnswer, LinkError>> {
        let mut state = self.state.lock().unwrap();
        if state.caught != Some(catch) {
            return None;
        }
        let answer = state.released.take()?;
        // As the real link: one that ran out before sends nothing.
        if answer != Ok(HeldAnswer::TimedOut) {
            state.log.push(format!("release {text}"));
        }
        Some(answer)
    }

    fn when_keys_come(&self, listeners: Listeners) {
        *self.listeners.lock().unwrap() = Some(Arc::new(listeners));
    }

    fn quit(&self) -> bool {
        let mut state = self.state.lock().unwrap();
        if !state.connected {
            return false;
        }
        state.log.push("quit".into());
        if state.quit_disconnects {
            state.connected = false;
        }
        true
    }
}

fn short() -> Timeouts {
    Timeouts {
        link: Duration::from_millis(200),
        reselect_after: Duration::from_millis(50),
        client: Duration::from_millis(150),
        reconnect_after: Duration::from_millis(50),
        answer: Duration::from_millis(300),
        total: Duration::from_millis(400),
        min_answer: Duration::from_millis(100),
        quit: Duration::from_millis(100),
        release_delay: Duration::ZERO,
        hold_ms: None,
    }
}

struct Setup {
    _dir: tempfile::TempDir,
    bundled: BundledInputMethod,
    installed: PathBuf,
    sources: Arc<FakeSources>,
    link: Arc<FakeLink>,
    host: Arc<FakeHost>,
    im: Arc<AppInputMethod>,
}

/// An app with a bundled input method; `installed` puts a copy (the
/// same) in place, `added` adds its source, `connected` links it up.
fn setup(installed: bool, added: bool, connected: bool) -> Setup {
    setup_with(installed, added, connected, short())
}

fn setup_with(installed: bool, added: bool, connected: bool, timeouts: Timeouts) -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let helpers = dir.path().join("DanyWhere.app/Contents/Helpers");
    fake_bundle(&helpers, NAME, OURS, Some(APP), "0.3.3", b"v1");
    let bundled = find_bundled(&helpers, APP).expect("bundled");
    let home = dir.path().join("home");
    let installed_path = paths::installed_path(&home, NAME);
    if installed {
        fake_bundle(
            &paths::input_methods_dir(&home),
            NAME,
            OURS,
            Some(APP),
            "0.3.3",
            b"v1",
        );
    }
    let added_ids: Vec<&str> = if added {
        vec![OURS, GERMAN, FRENCH]
    } else {
        vec![GERMAN, FRENCH]
    };
    let sources = Arc::new(FakeSources::new(&added_ids, GERMAN));
    let link = Arc::new(FakeLink::new(connected));
    let host = Arc::new(FakeHost::default());
    let im = Arc::new(AppInputMethod::new(
        Some(bundled.clone()),
        installed_path.clone(),
        sources.clone(),
        link.clone(),
        host.clone(),
        timeouts,
    ));
    Setup {
        _dir: dir,
        bundled,
        installed: installed_path,
        sources,
        link,
        host,
        im,
    }
}

fn ready() -> Setup {
    setup(true, true, true)
}

// --- added and status ---

#[test]
fn added_needs_the_bundle_the_copy_and_the_source() {
    assert!(ready().im.added());
    assert!(!setup(true, false, true).im.added(), "source not added");
    assert!(!setup(false, true, true).im.added(), "no copy installed");

    let s = ready();
    let without_bundle = AppInputMethod::new(
        None,
        s.installed.clone(),
        s.sources.clone(),
        s.link.clone(),
        s.host.clone(),
        short(),
    );
    assert!(!without_bundle.added(), "this build has no input method");
}

#[test]
fn status_reports_each_part() {
    assert_eq!(
        ready().im.status(),
        InputMethodStatus {
            available: true,
            installed: true,
            added: true,
            connected: true
        }
    );
    assert_eq!(
        setup(true, false, false).im.status(),
        InputMethodStatus {
            available: true,
            installed: true,
            added: false,
            connected: false
        }
    );
    assert_eq!(
        setup(false, false, false).im.status(),
        InputMethodStatus {
            available: true,
            installed: false,
            added: false,
            connected: false
        }
    );
    let s = ready();
    let without_bundle = AppInputMethod::new(
        None,
        PathBuf::new(),
        s.sources.clone(),
        Arc::new(FakeLink::new(false)),
        s.host.clone(),
        short(),
    );
    assert_eq!(without_bundle.status(), InputMethodStatus::default());
}

// --- not added: rule 1 doesn't apply ---

#[test]
fn without_the_source_nothing_is_selected() {
    let s = setup(true, false, true);
    s.im.begin(HoldKind::Recording);
    assert_eq!(
        s.im.insert("Hallo", s.im.newest_hold()),
        Err(InsertFailure::NotAdded)
    );
    s.im.end();
    assert!(s.sources.selected().is_empty());
    assert!(
        !s.link.log().iter().any(|line| line.starts_with("insert")),
        "{:?}",
        s.link.log()
    );
}

// --- begin, insert, end ---

#[test]
fn begin_selects_ours_and_end_goes_back() {
    let s = ready();
    s.im.begin(HoldKind::Recording);
    assert_eq!(s.sources.current(), OURS);
    assert_eq!(
        s.link.log(),
        vec![format!("layout {GERMAN}"), format!("restore {GERMAN}")]
    );

    s.im.end();

    assert_eq!(s.sources.selected(), vec![OURS, GERMAN]);
    assert_eq!(s.sources.current(), GERMAN);
    assert_eq!(
        s.link.log()[2..],
        ["restore null".to_string(), "layout null".to_string()]
    );
}

#[test]
fn the_layout_sent_is_the_one_in_use() {
    let s = ready();
    // An input method of another language is current; its layout is
    // the one typing used.
    s.sources
        .state
        .lock()
        .unwrap()
        .added
        .push("com.apple.inputmethod.Kotoeri".into());
    s.sources.user_selects("com.apple.inputmethod.Kotoeri");
    s.im.begin(HoldKind::Recording);
    assert_eq!(
        s.link.log(),
        vec![
            format!("layout {GERMAN}"),
            "restore com.apple.inputmethod.Kotoeri".to_string()
        ]
    );
    s.im.end();
    assert_eq!(s.sources.current(), "com.apple.inputmethod.Kotoeri");
}

#[test]
fn begin_with_ours_already_current_remembers_nothing() {
    let s = ready();
    s.sources.user_selects(OURS);
    s.im.begin(HoldKind::Recording);
    s.im.end();
    assert!(
        s.sources.selected().is_empty(),
        "{:?}",
        s.sources.selected()
    );
    assert_eq!(s.sources.current(), OURS, "the user's choice stays");
}

#[test]
fn a_source_the_user_chose_meanwhile_stays() {
    let s = ready();
    s.im.begin(HoldKind::Recording);
    s.sources.user_selects(FRENCH);
    s.im.end();
    assert_eq!(s.sources.selected(), vec![OURS]);
    assert_eq!(s.sources.current(), FRENCH);
}

#[test]
fn insert_after_begin_goes_straight_through() {
    let s = ready();
    s.im.begin(HoldKind::Recording);
    assert_eq!(
        s.im.insert("Hallo Welt", s.im.newest_hold()),
        Ok(Inserted {
            client: Some("com.apple.TextEdit".into())
        })
    );
    assert_eq!(s.sources.selected(), vec![OURS], "selected once");
    assert!(s.link.log().contains(&"insert Hallo Welt".to_string()));
    s.im.end();
    assert_eq!(s.sources.current(), GERMAN);
}

// --- stage 2: a key the input method caught for the text ---
mod caught_keys;

// --- a text field that doesn't report by itself (2026-11-24) ---

/// Ready, but no text field has the input method, and an insert then
/// answers `no_client`, as the real one does.
fn without_a_text_field() -> Setup {
    let s = ready();
    {
        let mut state = s.link.state.lock().unwrap();
        state.active = None;
        state.no_client_without_field = true;
    }
    s
}

#[test]
fn a_field_that_reports_only_after_the_activation_went_round_gets_the_text() {
    // The second dictation into the same field: macOS didn't connect
    // the field to the selected source, an activation of its app does.
    let s = without_a_text_field();
    let link = s.link.clone();
    s.sources.when_reconnected(move || {
        link.state.lock().unwrap().active = Some("com.apple.Safari".into());
    });
    s.im.begin(HoldKind::Recording);
    assert!(s.im.insert("Zweites Diktat", s.im.newest_hold()).is_ok());
    assert_eq!(s.sources.reconnects(), 1);
    s.im.end();
}

#[test]
fn danywhere_s_own_field_after_the_activation_went_round_gets_nothing() {
    // The app in front gives no field (its input source cache lacks the
    // source); while DanyWhere holds the activation for the round, its
    // own open window reports a focused field. The text must not go
    // there (2026-11-29, DanyWhere NoAX: four dictations landed in its
    // own window instead of TextEdit).
    let s = without_a_text_field();
    s.link.state.lock().unwrap().no_client_without_field = false;
    let link = s.link.clone();
    s.sources.when_reconnected(move || {
        link.state.lock().unwrap().active = Some(APP.into());
    });
    s.im.begin(HoldKind::Recording);
    assert_eq!(
        s.im.insert("Diktat für TextEdit", s.im.newest_hold()),
        Err(InsertFailure::NoClient)
    );
    assert!(
        !s.link.log().iter().any(|line| line.starts_with("insert")),
        "nothing was sent: {:?}",
        s.link.log()
    );
    s.im.end();
}

#[test]
fn the_field_in_front_that_reports_after_danywhere_s_own_window_gets_the_text() {
    // The round as it goes on macOS: while DanyWhere holds the
    // activation its own window reports first, the app in front reports
    // its field when the activation is back, about 130 ms later. Giving
    // up at the first report lost every such dictation (2026-12-01,
    // DanyWhere NoAX: 11 of 11 rounds once its window had been open).
    let s = without_a_text_field();
    let link = s.link.clone();
    s.sources.when_reconnected(move || {
        let mut state = link.state.lock().unwrap();
        state.active = Some(APP.into());
        state.reports_next = Some("com.apple.TextEdit".into());
    });
    s.im.begin(HoldKind::Recording);
    assert!(
        s.im.insert("Diktat für TextEdit", s.im.newest_hold())
            .is_ok(),
        "log: {:?}",
        s.link.log()
    );
    assert_eq!(s.sources.reconnects(), 1);
    s.im.end();
}

#[test]
fn danywhere_in_front_with_its_own_field_gets_the_text() {
    // Dictating into DanyWhere's own window on purpose: its field had
    // the input method before any round.
    let s = ready();
    s.link.state.lock().unwrap().active = Some(APP.into());
    s.im.begin(HoldKind::Recording);
    assert!(s.im.insert("Ein Prompt", s.im.newest_hold()).is_ok());
    assert_eq!(s.sources.reconnects(), 0);
    s.im.end();
}

#[test]
fn a_field_that_has_the_input_method_needs_no_round() {
    let s = ready();
    s.im.begin(HoldKind::Recording);
    assert!(s.im.insert("Erstes Diktat", s.im.newest_hold()).is_ok());
    assert_eq!(s.sources.reconnects(), 0);
    s.im.end();
}

#[test]
fn a_field_that_reports_soon_after_the_selection_needs_no_round() {
    let s = without_a_text_field();
    s.link.state.lock().unwrap().active_after = Some(Duration::from_millis(10));
    s.im.begin(HoldKind::Recording);
    assert!(s.im.insert("Erstes Diktat", s.im.newest_hold()).is_ok());
    assert_eq!(s.sources.reconnects(), 0);
    s.im.end();
}

#[test]
fn without_any_field_even_after_the_round_the_text_goes_as_without_it() {
    // The Finder, the desktop: the activation goes round once, then the
    // text waits as before.
    let s = without_a_text_field();
    s.im.begin(HoldKind::Recording);
    assert_eq!(
        s.im.insert("x", s.im.newest_hold()),
        Err(InsertFailure::NoClient)
    );
    assert_eq!(s.sources.reconnects(), 1);
    s.im.end();
}

// --- an input method that doesn't start (after its copy was replaced,
// 2026-11-24) ---

#[test]
fn an_input_method_that_doesnt_start_at_the_first_selection_starts_at_the_next() {
    // macOS didn't start the replaced input method when its source was
    // selected; the next selection of it did.
    let s = setup(true, true, false);
    let link = s.link.clone();
    let ours_selected = Arc::new(Mutex::new(0usize));
    let counted = ours_selected.clone();
    s.sources.when_selected(move |id| {
        if id != OURS {
            return;
        }
        let mut count = counted.lock().unwrap();
        *count += 1;
        if *count == 2 {
            let mut state = link.state.lock().unwrap();
            state.connected = true;
            state.active = Some("com.apple.TextEdit".into());
        }
    });
    s.im.begin(HoldKind::Recording);
    assert!(s.im.insert("Nach dem Update", s.im.newest_hold()).is_ok());
    assert_eq!(s.sources.selected(), vec![OURS, GERMAN, OURS]);
    s.im.end();
    assert_eq!(s.sources.current(), GERMAN);
}

#[test]
fn an_input_method_that_never_starts_is_selected_once_more_then_given_up() {
    let s = setup(true, true, false);
    s.im.begin(HoldKind::Recording);
    assert_eq!(
        s.im.insert("x", s.im.newest_hold()),
        Err(InsertFailure::NotConnected)
    );
    assert_eq!(s.sources.selected(), vec![OURS, GERMAN, OURS]);
    s.im.end();
    assert_eq!(s.sources.current(), GERMAN);
}

#[test]
fn insert_selects_ours_where_begin_could_not_and_end_goes_back() {
    let s = ready();
    s.sources.state.lock().unwrap().select_fails = true;
    s.im.begin(HoldKind::Recording);
    assert!(s.sources.selected().is_empty());
    s.sources.state.lock().unwrap().select_fails = false;
    assert!(s.im.insert("Paste Last", s.im.newest_hold()).is_ok());
    assert_eq!(s.sources.selected(), vec![OURS]);
    assert_eq!(
        s.link.log()[..2],
        [format!("layout {GERMAN}"), format!("restore {GERMAN}")]
    );
    s.im.end();
    assert_eq!(s.sources.selected(), vec![OURS, GERMAN]);
}

#[test]
fn insert_after_the_user_switched_returns_to_their_choice() {
    let s = ready();
    s.im.begin(HoldKind::Recording);
    s.sources.user_selects(FRENCH);
    assert!(s.im.insert("x", s.im.newest_hold()).is_ok());
    s.im.end();
    assert_eq!(s.sources.selected(), vec![OURS, OURS, FRENCH]);
    assert_eq!(s.sources.current(), FRENCH);
}

#[test]
fn an_end_without_its_begin_changes_nothing() {
    let s = ready();
    s.im.end();
    assert!(s.sources.selected().is_empty());
    assert!(s.link.log().is_empty(), "{:?}", s.link.log());
    s.im.begin(HoldKind::Recording);
    s.im.end();
    s.im.end();
    assert_eq!(
        s.sources.selected(),
        vec![OURS, GERMAN],
        "forgotten after the first end"
    );
    assert_eq!(
        s.link.log(),
        vec![
            format!("layout {GERMAN}"),
            format!("restore {GERMAN}"),
            "restore null".to_string(),
            "layout null".to_string()
        ]
    );
}

// --- holds: one per operation, the last one goes back ---

#[test]
fn overlapping_holds_go_back_only_when_the_last_ends() {
    let s = ready();
    // A dictation's recording, then the next one's while the first
    // one's text is still being inserted.
    s.im.begin(HoldKind::Recording);
    s.im.begin(HoldKind::Recording);
    assert_eq!(s.sources.selected(), vec![OURS], "selected once");
    s.im.end();
    assert_eq!(s.sources.current(), OURS, "the second recording keeps it");
    assert!(
        !s.link.log().contains(&"restore null".to_string()),
        "{:?}",
        s.link.log()
    );
    s.im.end();
    assert_eq!(s.sources.selected(), vec![OURS, GERMAN]);
    assert_eq!(s.sources.current(), GERMAN);
    assert_eq!(
        s.link.log()[2..],
        ["restore null".to_string(), "layout null".to_string()]
    );
}

#[test]
fn three_overlapping_operations_go_back_once_at_the_end() {
    let s = ready();
    s.im.begin(HoldKind::Recording); // dictation A
    s.im.begin(HoldKind::Recording); // dictation B records while A's text goes in
    assert!(s.im.insert("A", s.im.newest_hold()).is_ok());
    s.im.end(); // A is in
    s.im.begin(HoldKind::Recording); // "Paste Last" during B's recording
    assert!(s.im.insert("Paste Last", s.im.newest_hold()).is_ok());
    s.im.end();
    assert_eq!(s.sources.current(), OURS, "B still records");
    assert!(s.im.insert("B", s.im.newest_hold()).is_ok());
    s.im.end(); // B is in
    assert_eq!(s.sources.current(), GERMAN);
    assert_eq!(
        s.sources.selected(),
        vec![OURS, GERMAN],
        "selected once, back once"
    );
}

#[test]
fn inserting_changes_no_hold() {
    let s = ready();
    s.im.begin(HoldKind::Recording);
    assert!(s.im.insert("x", s.im.newest_hold()).is_ok());
    assert!(s.im.insert("y", s.im.newest_hold()).is_ok());
    s.im.end();
    assert_eq!(s.sources.current(), GERMAN, "one end for one begin");
}

// --- the current source can't be read (the main thread didn't answer) ---

fn current_unknown(s: &Setup, unknown: bool) {
    s.sources.state.lock().unwrap().current_unknown = unknown;
}

#[test]
fn begin_selects_nothing_while_the_current_source_is_unknown() {
    let s = ready();
    current_unknown(&s, true);
    s.im.begin(HoldKind::Recording);
    assert!(
        s.sources.selected().is_empty(),
        "{:?}",
        s.sources.selected()
    );
    assert!(s.link.log().is_empty(), "{:?}", s.link.log());
    s.im.end();
    assert!(s.sources.selected().is_empty());
    assert_eq!(s.sources.current(), GERMAN);
}

#[test]
fn insert_falls_back_while_the_current_source_is_unknown() {
    let s = ready();
    current_unknown(&s, true);
    s.im.begin(HoldKind::Recording);
    assert_eq!(
        s.im.insert("x", s.im.newest_hold()),
        Err(InsertFailure::NotSelected)
    );
    assert!(
        s.sources.selected().is_empty(),
        "{:?}",
        s.sources.selected()
    );
    assert!(
        !s.link.log().iter().any(|l| l.starts_with("insert")),
        "{:?}",
        s.link.log()
    );
    s.im.end();
    assert_eq!(s.sources.current(), GERMAN);
}

#[test]
fn a_hold_that_began_unknown_remembers_once_the_source_is_known() {
    let s = ready();
    current_unknown(&s, true);
    s.im.begin(HoldKind::Recording);
    current_unknown(&s, false);
    assert!(s.im.insert("x", s.im.newest_hold()).is_ok());
    s.im.end();
    assert_eq!(s.sources.selected(), vec![OURS, GERMAN]);
}

#[test]
fn the_last_end_goes_back_when_the_current_source_cant_be_read() {
    // Better back to the source from before than DanyWhere's left
    // selected.
    let s = ready();
    s.im.begin(HoldKind::Recording);
    current_unknown(&s, true);
    s.im.end();
    assert_eq!(s.sources.selected(), vec![OURS, GERMAN]);
}

#[test]
fn a_source_that_cant_be_selected() {
    let s = ready();
    s.sources.state.lock().unwrap().select_fails = true;
    assert_eq!(
        s.im.insert("x", s.im.newest_hold()),
        Err(InsertFailure::NotSelected)
    );
    assert!(!s.link.log().iter().any(|l| l.starts_with("insert")));
}

#[test]
fn no_link_in_time_is_not_connected() {
    let s = setup(true, true, false);
    let started = Instant::now();
    assert_eq!(
        s.im.insert("x", s.im.newest_hold()),
        Err(InsertFailure::NotConnected)
    );
    let took = started.elapsed();
    assert!(took >= short().link, "{took:?}");
    // Not how long the machine took: how long it meant to wait.
    let asked = s.link.asked();
    assert!(asked <= short().link, "asked to wait {asked:?}");
}

#[test]
fn it_waits_for_a_text_field_before_sending() {
    let s = ready();
    {
        let mut state = s.link.state.lock().unwrap();
        state.active = None;
        state.active_after = Some(Duration::from_millis(50));
    }
    s.link.answer_with(Ok(InsertAnswer::Inserted {
        client: Some("com.apple.Notes".into()),
    }));
    assert_eq!(
        s.im.insert("x", s.im.newest_hold()),
        Ok(Inserted {
            client: Some("com.apple.Notes".into())
        })
    );
    let log = s.link.log();
    let waited = log.iter().position(|l| l == "wait for a text field");
    let sent = log.iter().position(|l| l == "insert x");
    assert!(waited.is_some() && waited < sent, "{log:?}");
}

#[test]
fn without_a_text_field_it_still_asks_the_input_method() {
    let s = ready();
    s.link.state.lock().unwrap().active = None;
    s.link.answer_with(Ok(InsertAnswer::NoClient));
    assert_eq!(
        s.im.insert("x", s.im.newest_hold()),
        Err(InsertFailure::NoClient)
    );
    assert!(s.link.log().contains(&"insert x".to_string()));
}

#[test]
fn failures_of_the_input_method_are_failures() {
    let s = ready();
    s.link.answer_with(Ok(InsertAnswer::Error("error".into())));
    assert!(matches!(
        s.im.insert("x", s.im.newest_hold()),
        Err(InsertFailure::Failed(_))
    ));
}

#[test]
fn a_sent_insertion_without_an_answer_may_have_arrived() {
    let s = ready();
    s.link.answer_with(Err(LinkError::Disconnected));
    assert_eq!(
        s.im.insert("x", s.im.newest_hold()),
        Err(InsertFailure::Unanswered)
    );
    s.link.answer_with(Err(LinkError::Timeout));
    assert_eq!(
        s.im.insert("x", s.im.newest_hold()),
        Err(InsertFailure::Unanswered)
    );
}

#[test]
fn an_insertion_takes_at_most_the_total_time() {
    let s = ready();
    {
        let mut state = s.link.state.lock().unwrap();
        state.active = None;
        state.answer = Err(LinkError::Timeout);
    }
    let started = Instant::now();
    assert!(s.im.insert("x", s.im.newest_hold()).is_err());
    let took = started.elapsed();
    assert!(
        took >= short().total - Duration::from_millis(20),
        "{took:?}"
    );
    // Every wait is cut to what is left of `total`; the answer's least
    // time, `min_answer`, fits into it here.
    let asked = s.link.asked();
    assert!(asked <= short().total, "asked to wait {asked:?}");
}

// --- installing ---

#[test]
fn set_up_installs_registers_and_opens_settings() {
    let s = setup(false, false, false);
    s.im.set_up().expect("set up");
    assert!(s.installed.join("Contents/Info.plist").is_file());
    assert!(s.im.is_installed());
    assert_eq!(s.sources.registered(), vec![s.installed.clone()]);
    assert_eq!(s.host.settings_opened(), 1);
    assert!(s.host.terminated().is_empty(), "nothing to end");
}

#[test]
fn set_up_forgets_system_settings_cache_before_opening_them() {
    // Else System Settings, already opened once, doesn't list the source
    // under "+" (found in the first real run, 2026-11-24).
    for (copied, same) in [(false, false), (true, true)] {
        let s = setup(copied, false, same);
        s.im.set_up().expect("set up");
        // A running System Settings keeps its list in memory: it quits
        // first, then the cache goes, then it opens anew.
        assert_eq!(
            s.host.settings_steps(),
            vec!["quit", "forget cache", "open"],
            "copied {copied}"
        );
    }
}

#[test]
fn set_up_with_the_same_copy_only_registers_and_opens_settings() {
    let s = setup(true, false, true);
    s.im.set_up().expect("set up");
    assert_eq!(s.sources.registered(), vec![s.installed.clone()]);
    assert_eq!(s.host.settings_opened(), 1);
    assert!(!s.link.log().contains(&"quit".to_string()));
}

#[test]
fn set_up_replaces_an_outdated_copy_after_asking_it_to_quit() {
    let s = setup(true, false, true);
    fs::write(s.installed.join("Contents/MacOS/DanyWhereInput"), b"old").unwrap();
    s.im.set_up().expect("set up");
    assert!(s.link.log().contains(&"quit".to_string()));
    assert!(s.host.terminated().is_empty(), "it quit by itself");
    assert_eq!(
        fs::read(s.installed.join("Contents/MacOS/DanyWhereInput")).unwrap(),
        b"v1"
    );
}

#[test]
fn an_unlinked_old_copy_is_ended_by_its_bundle_id() {
    let s = setup(true, false, false);
    fs::write(s.installed.join("Contents/MacOS/DanyWhereInput"), b"old").unwrap();
    s.im.set_up().expect("set up");
    assert_eq!(s.host.terminated(), vec![OURS.to_string()]);
}

#[test]
fn one_that_doesnt_quit_in_time_is_ended() {
    let s = setup(true, false, true);
    s.link.state.lock().unwrap().quit_disconnects = false;
    fs::write(s.installed.join("Contents/MacOS/DanyWhereInput"), b"old").unwrap();
    s.im.set_up().expect("set up");
    assert!(s.link.log().contains(&"quit".to_string()));
    assert_eq!(s.host.terminated(), vec![OURS.to_string()]);
}

#[test]
fn set_up_without_a_bundled_input_method_fails() {
    let s = ready();
    let without_bundle = AppInputMethod::new(
        None,
        PathBuf::new(),
        s.sources.clone(),
        s.link.clone(),
        s.host.clone(),
        short(),
    );
    assert!(without_bundle.set_up().is_err());
    assert_eq!(s.host.settings_opened(), 0);
}

// --- startup ---

#[test]
fn at_start_an_outdated_copy_is_updated() {
    let s = setup(true, true, false);
    fs::write(s.installed.join("Contents/Info.plist"), b"old").unwrap();
    assert_eq!(s.im.update_installed_copy(), Ok(true));
    assert!(!crate::input_method::platform::install::differs(
        &s.bundled.path,
        &s.installed,
        &s.bundled.executable
    ));
    assert_eq!(s.sources.registered(), vec![s.installed.clone()]);
    assert_eq!(s.host.settings_opened(), 0, "no settings at start");
}

#[test]
fn at_start_the_same_copy_stays() {
    let s = ready();
    assert_eq!(s.im.update_installed_copy(), Ok(false));
    assert!(s.sources.registered().is_empty());
}

#[test]
fn at_start_nothing_is_installed_where_no_copy_is() {
    let s = setup(false, false, false);
    assert_eq!(s.im.update_installed_copy(), Ok(false));
    assert!(!s.installed.exists());
    assert!(s.sources.registered().is_empty());
}

#[test]
fn a_selection_left_over_after_a_crash_is_undone() {
    let s = ready();
    s.sources.user_selects(OURS);
    s.sources
        .state
        .lock()
        .unwrap()
        .added
        .push("com.apple.keylayout.ABC".into());
    assert!(s.im.leave_leftover_selection());
    assert_eq!(s.sources.current(), "com.apple.keylayout.ABC");

    let s = ready();
    assert!(!s.im.leave_leftover_selection());
    assert!(s.sources.selected().is_empty());
}

/// Starts `s`'s input method as the app does at startup and waits for
/// the work after installing it. Whether `install` had been called when
/// it returned, and whether the copy was still outdated then.
fn install_then_prepare(s: &Setup) -> Option<bool> {
    let seen: Arc<Mutex<Option<bool>>> = Arc::default();
    let prepared = {
        let seen = Arc::clone(&seen);
        let (bundled, installed) = (s.bundled.clone(), s.installed.clone());
        Arc::clone(&s.im).install_then_prepare(move |input_method| {
            assert!(input_method.status().available);
            *seen.lock().unwrap() = Some(crate::input_method::platform::install::differs(
                &bundled.path,
                &installed,
                &bundled.executable,
            ));
        })
    };
    let installed_at_once = *seen.lock().unwrap();
    prepared.expect("a thread").join().expect("it finished");
    installed_at_once
}

#[test]
fn at_start_it_is_installed_at_once_and_the_copy_updated_afterwards() {
    // An outdated copy whose input method doesn't quit in time: the
    // update waits for it, but the settings may ask right away.
    let s = setup(true, true, true);
    s.link.state.lock().unwrap().quit_disconnects = false;
    fs::write(s.installed.join("Contents/MacOS/DanyWhereInput"), b"old").unwrap();
    let installed_at_once = install_then_prepare(&s);
    assert_eq!(
        installed_at_once,
        Some(true),
        "installed before it returned, with the copy not yet updated"
    );
    assert!(!crate::input_method::platform::install::differs(
        &s.bundled.path,
        &s.installed,
        &s.bundled.executable
    ));
    assert_eq!(s.host.terminated(), vec![OURS.to_string()]);
}

#[test]
fn at_start_a_leftover_selection_is_undone_after_installing() {
    let s = ready();
    s.sources.user_selects(OURS);
    s.sources
        .state
        .lock()
        .unwrap()
        .added
        .push("com.apple.keylayout.ABC".into());
    let installed_at_once = install_then_prepare(&s);
    assert!(installed_at_once.is_some());
    assert_eq!(s.sources.current(), "com.apple.keylayout.ABC");
}

// --- the applications' input source caches (2026-11-29) ---

const TEXTEDIT: &str = "com.apple.TextEdit";
const OUTLOOK: &str = "com.microsoft.Outlook";
const SAFARI: &str = "com.apple.Safari";

/// `s`'s host with a cache folder of its own, in which TextEdit's and
/// Outlook's caches lack DanyWhere's source and Safari's lists it.
fn with_caches(s: &Setup) -> tempfile::TempDir {
    let caches = tempfile::tempdir().unwrap();
    write_app_cache(caches.path(), TEXTEDIT, &[GERMAN]);
    write_app_cache(caches.path(), OUTLOOK, &[GERMAN, FRENCH]);
    write_app_cache(caches.path(), SAFARI, &[GERMAN, OURS]);
    s.host.set_cache_dir(Some(caches.path().to_path_buf()));
    caches
}

fn hours(n: u64) -> Duration {
    Duration::from_secs(n * 3600)
}

#[test]
fn at_start_the_caches_that_lack_the_source_are_removed() {
    let s = ready();
    let caches = with_caches(&s);
    install_then_prepare(&s);
    assert!(!has_app_cache(caches.path(), TEXTEDIT));
    assert!(!has_app_cache(caches.path(), OUTLOOK));
    assert!(has_app_cache(caches.path(), SAFARI), "it knows the source");
}

#[test]
fn no_cache_is_removed_while_the_source_isnt_added() {
    let s = setup(true, false, true);
    let caches = with_caches(&s);
    install_then_prepare(&s);
    s.im.begin(HoldKind::Recording);
    s.im.end();
    assert!(has_app_cache(caches.path(), TEXTEDIT));
    assert!(!s.im.restart_needed(TEXTEDIT));
    assert!(has_app_cache(caches.path(), TEXTEDIT));
}

#[test]
fn the_first_begin_after_the_source_was_added_removes_the_caches_once() {
    // The user adds the source while DanyWhere runs.
    let s = setup(true, false, true);
    let caches = with_caches(&s);
    install_then_prepare(&s);
    assert!(has_app_cache(caches.path(), TEXTEDIT));
    s.sources.state.lock().unwrap().added.push(OURS.into());

    s.im.begin(HoldKind::Recording);
    s.im.end();
    assert!(!has_app_cache(caches.path(), TEXTEDIT));
    assert!(!has_app_cache(caches.path(), OUTLOOK));
    assert!(has_app_cache(caches.path(), SAFARI));

    // Once per run: a cache written since stays for the next start.
    write_app_cache(caches.path(), OUTLOOK, &[GERMAN]);
    s.im.begin(HoldKind::Recording);
    s.im.end();
    assert!(has_app_cache(caches.path(), OUTLOOK));
}

#[test]
fn an_app_launched_before_its_cache_was_removed_needs_a_restart() {
    let s = ready();
    let _caches = with_caches(&s);
    s.host.launch(TEXTEDIT, SystemTime::now() - hours(2));
    install_then_prepare(&s);
    assert!(s.im.restart_needed(TEXTEDIT));
    // Asked again before the restart: still.
    assert!(s.im.restart_needed(TEXTEDIT));
}

#[test]
fn an_app_launched_after_its_cache_was_removed_needs_no_restart() {
    let s = ready();
    let caches = with_caches(&s);
    s.host.launch(TEXTEDIT, SystemTime::now() - hours(2));
    install_then_prepare(&s);
    // The user restarted it: it built a new cache, with the source.
    s.host.launch(TEXTEDIT, SystemTime::now() + hours(1));
    write_app_cache(caches.path(), TEXTEDIT, &[GERMAN, OURS]);
    assert!(!s.im.restart_needed(TEXTEDIT));
    // Restarted, but without a cache yet: no restart either.
    s.host.launch(OUTLOOK, SystemTime::now() + hours(1));
    assert!(!s.im.restart_needed(OUTLOOK));
}

#[test]
fn an_app_whose_cache_lacks_the_source_now_needs_a_restart_and_loses_the_cache() {
    // A cache written after the start's removal, by an app launched
    // before the source was added and its cache built then.
    let s = ready();
    let caches = with_caches(&s);
    assert!(s.im.restart_needed(OUTLOOK));
    assert!(!has_app_cache(caches.path(), OUTLOOK));
    assert!(
        has_app_cache(caches.path(), TEXTEDIT),
        "only the app asked about"
    );
    // Until it restarts, it still needs one.
    s.host.launch(OUTLOOK, SystemTime::now() - hours(1));
    assert!(s.im.restart_needed(OUTLOOK));
}

#[test]
fn an_app_whose_cache_knows_the_source_or_was_never_removed_needs_no_restart() {
    let s = ready();
    let caches = with_caches(&s);
    s.host.launch(SAFARI, SystemTime::now() - hours(2));
    s.host
        .launch("com.apple.Terminal", SystemTime::now() - hours(2));
    assert!(!s.im.restart_needed(SAFARI));
    assert!(has_app_cache(caches.path(), SAFARI));
    // No cache, and DanyWhere removed none of it: not the reason.
    assert!(!s.im.restart_needed("com.apple.Terminal"));
}

#[test]
fn without_a_launch_date_or_a_cache_folder_no_restart_is_asked_for() {
    let s = ready();
    let caches = with_caches(&s);
    install_then_prepare(&s);
    // TextEdit's cache went at the start, but its launch is unknown.
    assert!(!s.im.restart_needed(TEXTEDIT));

    let s = ready();
    assert!(!s.im.restart_needed(TEXTEDIT), "no cache folder");
    assert!(has_app_cache(caches.path(), SAFARI));
}

#[test]
fn a_selection_a_running_dictation_holds_is_no_leftover() {
    // The app installs its input method before this runs, so a
    // dictation may already hold the source, even one the user had
    // selected by hand.
    for chosen_by_hand in [false, true] {
        let s = ready();
        s.sources
            .state
            .lock()
            .unwrap()
            .added
            .push("com.apple.keylayout.ABC".into());
        if chosen_by_hand {
            s.sources.user_selects(OURS);
        }
        s.im.begin(HoldKind::Recording);
        assert!(!s.im.leave_leftover_selection(), "by hand {chosen_by_hand}");
        assert_eq!(s.sources.current(), OURS, "by hand {chosen_by_hand}");
    }
}

// --- stage 2: the field kept during a recording ---

const RETURN_KEY: CatchKey = CatchKey { code: 36, mods: 0 };

/// A recording whose end key the input method is armed for, its field
/// gone: what the test stand saw, 2026-12-19.
fn recording_without_field() -> Setup {
    let s = ready();
    s.im.begin(HoldKind::Recording);
    s.im.catch_keys(&[RETURN_KEY], 4000, Some(s.im.newest_hold()));
    s.link.state.lock().unwrap().active = None;
    s
}

/// From now on a selection of DanyWhere's source gives TextEdit's field
/// the input method.
fn field_comes_when_selected(s: &Setup) {
    let link = s.link.clone();
    s.sources.when_selected(move |id| {
        if id == OURS {
            link.state.lock().unwrap().active = Some("com.apple.TextEdit".into());
        }
    });
}

/// From now on the activation round gives TextEdit's field the input
/// method.
fn field_comes_with_the_round(s: &Setup) {
    let link = s.link.clone();
    s.sources.when_reconnected(move || {
        link.state.lock().unwrap().active = Some("com.apple.TextEdit".into());
    });
}

#[test]
fn a_field_lost_to_another_source_gets_its_source_again() {
    let s = recording_without_field();
    // Something selected the layout from before again behind its back.
    s.sources.user_selects(GERMAN);
    field_comes_when_selected(&s);
    field_comes_with_the_round(&s);
    s.im.keep_field();
    assert_eq!(s.sources.current(), OURS);
    assert_eq!(
        s.link.active_client().as_deref(),
        Some("com.apple.TextEdit")
    );
    assert_eq!(s.sources.reconnects(), 0, "the selection was enough");
    // The recording's end still goes back to the source from before.
    s.im.end();
    assert_eq!(s.sources.current(), GERMAN);
}

#[test]
fn a_field_lost_while_the_source_stays_takes_the_activation_round() {
    let s = recording_without_field();
    field_comes_with_the_round(&s);
    let selected = s.sources.selected();
    s.im.keep_field();
    assert_eq!(s.sources.reconnects(), 1);
    assert_eq!(s.sources.selected(), selected, "nothing selected");
    assert_eq!(
        s.link.active_client().as_deref(),
        Some("com.apple.TextEdit")
    );
}

#[test]
fn a_field_that_comes_back_by_itself_needs_nothing() {
    let s = recording_without_field();
    s.link.state.lock().unwrap().active_after = Some(Duration::from_millis(5));
    let selected = s.sources.selected();
    s.im.keep_field();
    assert_eq!(s.sources.reconnects(), 0);
    assert_eq!(s.sources.selected(), selected);
}

#[test]
fn a_field_is_brought_back_once_per_armed_catch() {
    let s = recording_without_field();
    // Nothing brings it back: the person left the field, say.
    s.im.keep_field();
    s.im.keep_field();
    assert_eq!(s.sources.reconnects(), 1, "once for this catch");
    // Armed anew (a key was caught and the recording goes on).
    s.im.catch_keys(&[], 4000, None);
    s.im.catch_keys(&[RETURN_KEY], 4000, Some(s.im.newest_hold()));
    s.im.keep_field();
    assert_eq!(s.sources.reconnects(), 2);
}

#[test]
fn no_field_is_brought_back_without_a_hold_or_an_armed_catch() {
    // No recording holds the source.
    let s = ready();
    s.im.catch_keys(&[RETURN_KEY], 4000, None);
    s.link.state.lock().unwrap().active = None;
    s.sources.user_selects(GERMAN);
    s.im.keep_field();
    assert_eq!(s.sources.reconnects(), 0);
    assert_eq!(s.sources.current(), GERMAN);
    // A recording without an end key to catch.
    let s = ready();
    s.im.begin(HoldKind::Recording);
    s.link.state.lock().unwrap().active = None;
    s.im.keep_field();
    assert_eq!(s.sources.reconnects(), 0);
    // Ended: no hold any more.
    let s = recording_without_field();
    s.im.end();
    s.im.keep_field();
    assert_eq!(s.sources.reconnects(), 0);
}

#[test]
fn a_source_that_cant_be_read_is_left_alone() {
    let s = recording_without_field();
    s.sources.state.lock().unwrap().current_unknown = true;
    let selected = s.sources.selected();
    s.im.keep_field();
    assert_eq!(s.sources.selected(), selected);
    assert_eq!(s.sources.reconnects(), 0);
}

#[test]
fn a_field_lost_before_its_catch_was_armed_is_brought_back_once_it_is() {
    // The test stand's order (2026-12-19, ⇧↩): `active` in TextEdit, 1 ms
    // later `inactive`, then the catch armed with no field, the source still
    // DanyWhere's. The field's change came before the catch, when nothing
    // was armed to keep a field for.
    let s = ready();
    s.im.begin(HoldKind::Recording);
    s.link.state.lock().unwrap().active = Some("com.apple.TextEdit".into());
    s.link.state.lock().unwrap().active = None;
    s.im.keep_field(); // the field's listener: no catch armed yet
    assert_eq!(s.sources.reconnects(), 0);
    field_comes_with_the_round(&s);
    let bring_back =
        s.im.catch_keys(&[RETURN_KEY], 4000, Some(s.im.newest_hold()));
    assert!(
        bring_back,
        "armed without a field: one is to be brought back"
    );
    s.im.keep_field();
    assert_eq!(s.sources.reconnects(), 1);
    assert_eq!(
        s.link.active_client().as_deref(),
        Some("com.apple.TextEdit")
    );
    assert!(s.im.has_field());
}

#[test]
fn arming_with_a_field_or_disarming_brings_nothing_back() {
    let s = ready();
    s.im.begin(HoldKind::Recording);
    assert!(
        !s.im
            .catch_keys(&[RETURN_KEY], 4000, Some(s.im.newest_hold())),
        "a field has it"
    );
    s.link.state.lock().unwrap().active = None;
    assert!(!s.im.catch_keys(&[], 4000, None), "nothing armed");
    s.im.end();
}

#[test]
fn the_test_builds_hold_takes_the_place_of_the_apps() {
    let s = setup_with(
        true,
        true,
        true,
        Timeouts {
            hold_ms: Some(2500),
            ..short()
        },
    );
    s.im.begin(HoldKind::Recording);
    s.im.catch_keys(&[RETURN_KEY], 1500, Some(s.im.newest_hold()));
    assert_eq!(
        s.link.log().last().map(String::as_str),
        Some("catch 1 key(s) for 2500 ms")
    );
    // Elsewhere the app's.
    let s = ready();
    s.im.begin(HoldKind::Recording);
    s.im.catch_keys(&[RETURN_KEY], 1500, Some(s.im.newest_hold()));
    assert_eq!(
        s.link.log().last().map(String::as_str),
        Some("catch 1 key(s) for 1500 ms")
    );
}

#[test]
fn a_recording_that_ends_while_its_field_is_brought_back_keeps_the_persons_source() {
    // The person's own input source (a Japanese input method, say) came
    // back during the recording; the recording ends while `keep_field`
    // still waits for a field to come by itself. Its end put the person's
    // source back, and nothing may select DanyWhere's after it.
    let s = recording_without_field();
    s.sources.user_selects(GERMAN);
    let im = Arc::clone(&s.im);
    s.link.while_waiting(move || {
        im.catch_keys(&[], 4000, None);
        im.end();
    });
    let selected = s.sources.selected();
    s.im.keep_field();
    assert_eq!(s.sources.current(), GERMAN);
    assert_eq!(
        s.sources.selected(),
        selected,
        "nothing selected after the end"
    );
    assert_eq!(s.sources.reconnects(), 0);
}

#[test]
fn a_catch_disarmed_while_its_field_is_brought_back_takes_no_activation_round() {
    // The recording ended (its catch disarmed) while another dictation
    // still holds the source: no round for a recording that is over.
    let s = recording_without_field();
    let im = Arc::clone(&s.im);
    s.link.while_waiting(move || {
        im.catch_keys(&[], 4000, None);
    });
    s.im.keep_field();
    assert_eq!(s.sources.reconnects(), 0);
    s.im.end();
}
