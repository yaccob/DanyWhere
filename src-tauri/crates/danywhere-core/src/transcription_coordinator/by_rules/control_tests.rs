//! The thread with the rules deciding, against a microphone that does what it
//! likes, and after a crash.

use super::*;
use crate::append_text::KeyPlatform;
use crate::settings::KeyboardImplementation;
use crate::workflow::KeptWorkflows;

const KEY: &str = "ctrl+space";

/// An app that only has a microphone.
struct App {
    kept: Arc<Kept>,
    open: bool,
    /// The microphone stays open, whatever it is told.
    stuck: bool,
    panics: bool,
    /// The recording session, counted by the starts.
    session: u64,
    did: Vec<String>,
}

impl App {
    fn closes(&mut self, by: &str) {
        self.did.push(by.to_string());
        self.open &= self.stuck;
    }
}

impl EffectRunner for App {
    fn start(&mut self, _: &str, _: &str) -> bool {
        self.did.push("start".to_string());
        self.open = true;
        self.session += 1;
        true
    }
    fn stop(&mut self, binding_id: &str, _: &str, end: &EndChoice) {
        self.closes(&format!("stop {binding_id} {end:?}"));
        assert!(!std::mem::take(&mut self.panics), "as asked");
    }
    fn discard(&mut self, _: &str) {
        self.closes("discard");
    }
    fn cancel(&mut self, _: &Cancelling) {
        self.closes("cancel");
    }
    fn phase(&mut self, _: RecordingPhase) {}
    fn phase_changed(&mut self, _: DictationPhase, _: DictationPhase) {}
    fn roles(&mut self, _: &str) -> crate::start_keys::Roles {
        Default::default()
    }
    fn workflow(&mut self) -> Option<Arc<Kept>> {
        Some(self.kept.clone())
    }
    fn stopped_session(&mut self) -> Option<u64> {
        Some(self.session)
    }
    fn records(&mut self) -> Option<bool> {
        Some(self.open)
    }
}

struct Thread {
    control: Control<App>,
    now: Instant,
}

impl Thread {
    fn new() -> Self {
        let platform = KeyPlatform::Macos;
        let facts = crate::settings::SystemFacts {
            platform: Some(platform),
            ..Default::default()
        };
        let settings = crate::settings::get_default_settings_for(&facts);
        let library = KeyboardImplementation::Tauri;
        let app = App {
            kept: KeptWorkflows::default().of(&settings, platform, library),
            open: false,
            stuck: false,
            panics: false,
            session: 0,
            did: Vec::new(),
        };
        Self {
            control: Control::new(app, PhaseBoard::default()),
            now: Instant::now(),
        }
    }

    fn take(&mut self, command: Option<Command>) {
        self.now += Duration::from_millis(100);
        let (control, now) = (&mut self.control, self.now);
        if catch_unwind(AssertUnwindSafe(|| control.take(command, now))).is_err() {
            control.recover();
        }
    }

    fn tap(&mut self) {
        for is_pressed in [true, false] {
            self.take(Some(Command::Input(InputEvent {
                binding_id: "start".to_string(),
                hotkey_string: KEY.to_string(),
                is_pressed,
                hold_threshold: Duration::from_millis(300),
                external: None,
                received_at: self.now + Duration::from_millis(100),
                roles: Default::default(),
            })));
            self.take(None);
        }
    }

    fn did(&mut self) -> Vec<String> {
        std::mem::take(&mut self.control.runner.did)
    }

    fn worked(&mut self) {
        self.take(Some(Command::ProcessingFinished));
    }
}

#[test]
fn a_recording_whose_microphone_closed_ends_with_what_it_holds() {
    let mut thread = Thread::new();
    thread.tap();
    assert_eq!(thread.did(), ["start"]);
    thread.control.runner.open = false;
    thread.take(None);
    let did = thread.did();
    assert!(did.len() == 1 && did[0].ends_with("InsertOnly"), "{did:?}");
    assert!(matches!(
        thread.control.phase(),
        DictationPhase::Processing { .. }
    ));
    thread.worked();
    assert_eq!(thread.control.phase(), DictationPhase::Idle);
    // And the key starts the next one.
    thread.tap();
    assert_eq!(thread.did(), ["start"]);
}

#[test]
fn a_microphone_open_at_rest_is_closed_and_its_text_comes() {
    let mut thread = Thread::new();
    thread.tap();
    thread.tap();
    thread.worked();
    assert_eq!(thread.did().len(), 2);
    thread.control.runner.open = true;
    thread.take(None);
    let did = thread.did();
    assert!(did.len() == 1 && did[0].ends_with("InsertOnly"), "{did:?}");
    thread.worked();
    assert_eq!(thread.did(), Vec::<String>::new());
    assert!(!thread.control.runner.open);
}

#[test]
fn a_microphone_that_stays_open_is_not_worked_on_for_ever() {
    let mut thread = Thread::new();
    thread.tap();
    thread.tap();
    thread.did();
    thread.control.runner.open = true;
    thread.control.runner.stuck = true;
    thread.worked();
    assert_eq!(thread.did().len(), 1);
    thread.control.runner.stuck = false;
    thread.control.runner.open = true;
    thread.worked();
    assert_eq!(thread.did(), ["discard"]);
    assert!(!thread.control.runner.open);
}

/// The end of the dictation from before the crash comes while the next one
/// already records: that one goes on, and its own key ends it.
#[test]
fn after_a_crash_the_end_of_the_last_dictation_ends_nothing() {
    let mut thread = Thread::new();
    thread.tap();
    thread.control.runner.panics = true;
    thread.tap();
    assert_eq!(thread.control.phase(), DictationPhase::Idle);
    thread.did();
    thread.tap();
    assert_eq!(thread.did(), ["start"]);
    thread.worked();
    assert!(thread.control.phase().records_shown());
    assert!(thread.control.runner.open);
    thread.tap();
    assert!(!thread.control.runner.open);
    assert_eq!(thread.did().len(), 1);
}

/// The same while the next one is worked on already: a start that waits for
/// that one doesn't begin with the end of the other.
#[test]
fn the_end_of_an_older_dictation_is_not_the_last_one_s() {
    let mut thread = Thread::new();
    thread.tap();
    thread.control.runner.panics = true;
    thread.tap();
    thread.tap();
    thread.tap();
    thread.did();
    thread.tap();
    thread.take(Some(Command::ProcessingFinishedOf(1)));
    assert_eq!(thread.did(), Vec::<String>::new());
    assert!(matches!(
        thread.control.phase(),
        DictationPhase::Processing { .. }
    ));
    thread.take(Some(Command::ProcessingFinishedOf(2)));
    assert_eq!(thread.did(), ["start"]);
}
