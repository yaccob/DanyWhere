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
    /// The exit told for the next stop.
    told: Option<(Followed, String)>,
    /// The one each stop so far was told.
    ended: Vec<Option<(Followed, String)>>,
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
        self.ended.push(self.told.take());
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
    fn ended_through(&mut self, followed: Followed, exit: String) {
        self.told = Some((followed, exit));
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
            told: None,
            ended: Vec::new(),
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
            self.edge(KEY, is_pressed, self.now + Duration::from_millis(100));
            self.take(None);
        }
    }

    /// `keys` went down or up at `at`, and that is heard of now.
    fn edge(&mut self, keys: &str, is_pressed: bool, at: Instant) {
        self.take(Some(Command::Input(InputEvent {
            binding_id: "start".to_string(),
            hotkey_string: keys.to_string(),
            is_pressed,
            hold_threshold: Duration::from_millis(300),
            external: None,
            received_at: at,
            roles: Default::default(),
        })));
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

/// Two exits of one end may do something else, so a stop is told which one the
/// recording ended through, in the workflow that has it: also where the key that
/// ends it is the first of another profile that came to the front meanwhile.
#[test]
fn a_stop_is_told_the_exit_the_recording_ended_through() {
    for layer in ["default", "other"] {
        let mut thread = Thread::new();
        thread.tap();
        if layer == "other" {
            thread.control.runner.kept = kept(|settings| settings.hold_keys.clear());
            thread.control.runner.layer = layer;
            thread.take(Some(Command::WorkflowChanged));
        }
        thread.tap();
        let app = &thread.control.runner;
        let [Some((followed, exit))] = &app.ended[..] else {
            panic!("{layer}: {:?}", app.ended.len());
        };
        assert_eq!(followed.layer, layer);
        assert!(Arc::ptr_eq(&followed.kept, &app.kept), "{layer}");
        let mut exits = followed.kept.made.workflow.exits.iter();
        let exit = exits.find(|one| one.id == *exit).expect("a drawn one");
        let stops =
            |step: &crate::workflow::Step| step.action == crate::workflow::Action::StopRecording;
        assert!(exit.steps.iter().any(stops), "{layer}: {exit:?}");
    }
}

/// The exit of one dictation is never the next one's: not while the first is
/// still worked on, not after a cancel, and an end no key makes has none.
#[test]
fn an_exit_counts_for_its_own_stop_alone() {
    let mut thread = Thread::new();
    let no_key = |thread: &mut Thread| thread.take(Some(Command::Finish { end: None }));
    let closed = |thread: &mut Thread| {
        thread.control.runner.open = false;
        thread.take(None);
    };
    thread.tap();
    thread.tap();
    // Begins as the first one's text is there.
    thread.tap();
    thread.worked();
    no_key(&mut thread);
    thread.worked();
    thread.tap();
    thread.take(Some(Command::Cancel));
    thread.tap();
    closed(&mut thread);
    thread.worked();
    thread.tap();
    thread.tap();
    let drawn = |(followed, exit): &(Followed, String)| {
        let mut exits = followed.kept.made.workflow.exits.iter();
        exits.any(|one| one.id == *exit)
    };
    let app = &thread.control.runner;
    let by_a_key: Vec<_> = app
        .ended
        .iter()
        .map(|told| told.as_ref().is_some_and(drawn))
        .collect();
    assert_eq!(by_a_key, [true, false, false, true], "{:?}", app.did);
    assert!(app.told.is_none());
}

/// The key that began was still down as another one ended the recording, and it
/// is heard late to have gone up long before: it was tapped. What was carried
/// out stays as it is, and the next stop, which no key makes, has no exit.
#[test]
fn a_release_heard_late_leaves_no_exit_for_the_next_stop() {
    const ENDS: &str = "ctrl+e";
    let mut thread = Thread::new();
    thread.control.runner.kept = kept(|settings| {
        settings.end_keys.push(crate::end_keys::EndKey {
            id: "e".to_string(),
            shortcut: ENDS.to_string(),
            ..Default::default()
        });
    });
    let soon = Duration::from_millis(100);
    let pressed = thread.now + soon;
    thread.edge(KEY, true, pressed);
    for _ in 0..5 {
        thread.take(None);
    }
    for is_pressed in [true, false] {
        thread.edge(ENDS, is_pressed, thread.now + soon);
    }
    thread.edge(KEY, false, pressed + soon);
    assert_eq!(thread.did().len(), 2, "it began and was ended");
    thread.worked();
    thread.tap();
    thread.control.runner.open = false;
    thread.take(None);
    let app = &thread.control.runner;
    let told: Vec<_> = app.ended.iter().map(Option::is_some).collect();
    assert_eq!(told, [true, false], "{:?}", app.did);
}
