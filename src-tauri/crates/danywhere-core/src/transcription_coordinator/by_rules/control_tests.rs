//! The thread with the rules deciding, against a microphone that does what it
//! likes, and after a crash.

use super::*;
use crate::append_text::KeyPlatform;
use crate::settings::KeyboardImplementation;
use crate::workflow::{Followed, KeptWorkflows};

const KEY: &str = "ctrl+space";

/// An app that only has a microphone.
struct App {
    kept: Arc<Kept>,
    open: bool,
    /// The microphone stays open, whatever it is told.
    stuck: bool,
    panics: bool,
    /// The microphone can't be cut.
    refuses: bool,
    layer: &'static str,
    /// The recording session, counted by the starts.
    session: u64,
    did: Vec<String>,
    followed: Option<Followed>,
    /// The exit named when the last recording stopped.
    ended: Option<String>,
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
        self.ended = self.followed.take().and_then(|followed| followed.ended);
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
    fn workflow_layer(&mut self) -> Option<String> {
        Some(self.layer.to_string())
    }
    fn workflow_followed(&mut self, followed: Option<Followed>) {
        self.followed = followed;
    }
    fn begin_instruction(&mut self, _: &str, _: &str, _: Instant) -> bool {
        self.did.push("cut".to_string());
        !self.refuses
    }
    fn stopped_session(&mut self) -> Option<u64> {
        Some(self.session)
    }
    fn records(&mut self) -> Option<bool> {
        Some(self.open)
    }
}

/// The factory's workflow, with its settings changed.
fn kept(change: impl FnOnce(&mut crate::settings::AppSettings)) -> Arc<Kept> {
    let platform = KeyPlatform::Macos;
    let facts = crate::settings::SystemFacts {
        platform: Some(platform),
        ..Default::default()
    };
    let mut settings = crate::settings::get_default_settings_for(&facts);
    change(&mut settings);
    KeptWorkflows::default().of(&settings, platform, KeyboardImplementation::Tauri)
}

struct Thread {
    control: Control<App>,
    now: Instant,
}

impl Thread {
    fn new() -> Self {
        let app = App {
            kept: kept(|_| {}),
            open: false,
            stuck: false,
            panics: false,
            refuses: false,
            layer: "default",
            session: 0,
            did: Vec::new(),
            followed: None,
            ended: None,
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

/// A service's recording, whose microphone can't be cut for the instruction:
/// the text is recorded on, also once the key goes up after the hold time, and
/// ends with the service.
#[test]
fn a_service_s_recording_that_is_not_cut_goes_on() {
    let mut thread = Thread::new();
    thread.control.runner.refuses = true;
    let id = thread.control.runner.kept.values.instruction_keys[0]
        .id
        .clone();
    let start = Command::StartLocked {
        binding_id: "start".to_string(),
    };
    thread.take(Some(start));
    for _ in 0..2 {
        assert!(thread.control.runner.open);
        for is_pressed in [true, false] {
            thread.take(Some(Command::InstructionKey {
                instruction_id: id.clone(),
                key: "tab".to_string(),
                is_pressed,
                hold_threshold: Duration::from_millis(300),
                received_at: thread.now + Duration::from_millis(100),
            }));
            (0..5).for_each(|_| thread.take(None));
        }
    }
    assert_eq!(thread.did(), ["start", "cut", "cut"]);
    assert!(thread.control.phase().records_shown());
    thread.take(Some(Command::Finish { end: None }));
    let did = thread.did();
    assert!(did.len() == 1 && did[0].starts_with("stop"), "{did:?}");
}

/// A dictation begins in one profile, another comes to the front, whose hold
/// shortcut on the same key has another id, and a field's button ends the
/// dictation with that one: the end is said in the id of the first.
#[test]
fn a_field_s_end_is_said_as_in_the_profile_the_dictation_began_in() {
    let mut thread = Thread::new();
    let first = thread.control.runner.kept.values.hold_keys[0].id.clone();
    thread.tap();
    assert_eq!(thread.did(), ["start"]);
    thread.control.runner.kept = kept(|settings| settings.hold_keys[0].id = "other".to_string());
    thread.control.runner.layer = "other";
    thread.take(Some(Command::WorkflowChanged));
    thread.take(Some(Command::Input(InputEvent {
        binding_id: "start".to_string(),
        hotkey_string: String::new(),
        is_pressed: true,
        hold_threshold: Duration::ZERO,
        external: Some(EndChoice::Held("other".to_string()).into()),
        received_at: thread.now,
        roles: Default::default(),
    })));
    let did = thread.did();
    let end = format!("{:?}", EndChoice::Held(first));
    assert!(
        did.len() == 1 && did[0].ends_with(&end),
        "{did:?}, not {end}"
    );
}

/// Two exits of one end may do something else, so a dictation is told which one
/// it ended through before its recording stops.
#[test]
fn a_stop_is_told_the_exit_the_recording_ended_through() {
    let mut thread = Thread::new();
    thread.tap();
    assert_eq!(thread.control.runner.ended, None);
    thread.tap();
    let app = &thread.control.runner;
    let ended = app.ended.as_deref().expect("the exit");
    let mut exits = app.kept.made.workflow.exits.iter();
    let exit = exits.find(|exit| exit.id == ended).expect("a drawn one");
    let stops =
        |step: &crate::workflow::Step| step.action == crate::workflow::Action::StopRecording;
    assert!(exit.steps.iter().any(stops), "{exit:?}");
}
