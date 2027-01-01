//! The thread with the rules deciding, against a microphone that does what it
//! likes, and after a crash.

use super::*;
use crate::append_text::KeyPlatform;
use crate::dictation_snapshot::{build_at_end, SnapshotInputs};
use crate::settings::KeyboardImplementation;
use crate::workflow::{Exit, Followed, KeptWorkflows};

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
    /// What each stop took along (`EffectRunner::keep_keys`).
    kept_keys: KeptKeys,
    /// Since when and until when what was typed goes nowhere.
    dropped: Vec<(Instant, Instant)>,
    /// The workflow of the profile that comes to the front while the
    /// microphone opens.
    comes: Option<Arc<Kept>>,
    /// Since when the next start holds back what is typed, if it does, as told.
    typed: Option<Option<Instant>>,
    /// What each start that showed was told.
    held: Vec<Option<Option<Instant>>>,
    /// The moment each cut was asked for at.
    cut_at: Vec<Instant>,
}

impl App {
    /// Whether each start that showed was told to hold back what is typed.
    fn holds(&self) -> Vec<Option<bool>> {
        let held = self.held.iter();
        held.map(|told| told.map(|since| since.is_some())).collect()
    }

    fn closes(&mut self, by: &str) {
        self.did.push(by.to_string());
        self.open &= self.stuck;
    }
}

impl EffectRunner for App {
    fn start(&mut self, _: &str, _: &str) -> bool {
        self.did.push("start".to_string());
        if let Some(kept) = self.comes.take() {
            (self.kept, self.layer) = (kept, "other");
        }
        self.open = true;
        self.session += 1;
        true
    }
    fn stop(&mut self, binding_id: &str, _: &str, end: &EndChoice) {
        let told = self.told.take();
        self.ended.push(told.clone());
        let stored = &crate::settings::AppSettings {
            active_profile_id: self.layer.to_string(),
            ..Default::default()
        };
        let inputs = SnapshotInputs {
            stored,
            own_profile: None,
            end,
            binding_id,
            transcribed_with_end_values: false,
            streaming: false,
            session: self.session,
            cancel_generation: 0,
            collected: &crate::context_collection::NoCollection,
            recording_began_ms: 0,
        };
        let snapshot = build_at_end(inputs, told, None, false);
        let snapshot = snapshot.ended_by("", std::mem::take(&mut self.kept_keys));
        self.dropped.extend(snapshot.dropped_typed());
        self.closes(&format!("stop {binding_id} {end:?}"));
        assert!(!std::mem::take(&mut self.panics), "as asked");
    }
    fn discard(&mut self, _: &str) {
        self.closes("discard");
    }
    fn cancel(&mut self, _: &Cancelling) {
        self.closes("cancel");
    }
    fn holds_typed(&mut self, since: Option<Instant>) {
        self.typed = Some(since);
    }
    fn phase(&mut self, phase: RecordingPhase) {
        if phase == RecordingPhase::Started {
            self.held.push(self.typed.take());
        }
    }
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
    fn keep_keys(&mut self, kept: KeptKeys) {
        self.kept_keys = kept;
    }
    fn begin_instruction(&mut self, _: &str, _: &str, pressed_at: Instant) -> bool {
        self.did.push("cut".to_string());
        self.cut_at.push(pressed_at);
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
    kept_with(KeyboardImplementation::Tauri, change)
}

fn kept_with(
    library: KeyboardImplementation,
    change: impl FnOnce(&mut crate::settings::AppSettings),
) -> Arc<Kept> {
    let platform = KeyPlatform::Macos;
    let facts = crate::settings::SystemFacts {
        platform: Some(platform),
        ..Default::default()
    };
    let mut settings = crate::settings::get_default_settings_for(&facts);
    settings.keyboard_implementation = library;
    change(&mut settings);
    KeptWorkflows::default().of(&settings, platform, library)
}

fn on_its_key(exit: &Exit) -> bool {
    let keys = exit.keys.as_deref();
    keys.is_some_and(|keys| crate::workflow::keys::same_key(keys, KEY))
}

/// `kept`, where what was typed is appended only by the ends that `append` it.
fn appending(append: impl Fn(&Exit) -> bool, kept: Arc<Kept>) -> Arc<Kept> {
    let mut made = kept.made.clone();
    for exit in &mut made.workflow.exits {
        if !append(exit) {
            crate::end_steps::append_typed(&mut exit.steps, false);
        }
    }
    Arc::new(Kept::of(made, true, kept.values.clone(), kept.made_with))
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
            kept_keys: KeptKeys::default(),
            dropped: Vec::new(),
            comes: None,
            typed: None,
            held: Vec::new(),
            cut_at: Vec::new(),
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

/// The instruction key's press is heard of only once time went on: the recording
/// is cut where the key was pressed, one of the workflow as well as a service's.
#[test]
fn a_recording_is_cut_at_the_moment_its_key_was_pressed() {
    for by_a_service in [false, true] {
        let mut thread = Thread::new();
        match by_a_service {
            true => thread.take(Some(Command::StartLocked {
                binding_id: "start".to_string(),
            })),
            false => thread.tap(),
        }
        thread.take(None);
        let id = thread.control.runner.kept.values.instruction_keys[0]
            .id
            .clone();
        let pressed = thread.now - Duration::from_millis(8);
        thread.take(Some(Command::InstructionKey {
            instruction_id: id,
            key: "tab".to_string(),
            is_pressed: true,
            hold_threshold: Duration::from_millis(300),
            received_at: pressed,
        }));
        let app = &thread.control.runner;
        assert_eq!(app.did, ["start", "cut"], "by a service: {by_a_service}");
        assert_eq!(app.cut_at, [pressed], "by a service: {by_a_service}");
    }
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

/// What is typed is held back as the workflow the dictation follows says: not
/// as the one of a profile that came to the front while the microphone opened,
/// which the next key takes up.
#[test]
fn a_dictation_holds_back_what_is_typed_as_the_workflow_it_follows() {
    for (began, comes) in [(true, false), (false, true)] {
        let mut thread = Thread::new();
        thread.control.runner.kept = appending(|_| began, kept(|_| {}));
        thread.control.runner.comes = Some(appending(|_| comes, kept(|_| {})));
        thread.tap();
        assert_eq!(thread.control.runner.holds(), [Some(began)]);
    }
}

/// A key that may be one typed shows its recording only once it is held.
#[test]
fn a_recording_that_shows_later_is_told_what_it_holds_back_then() {
    for appends in [true, false] {
        let mut thread = Thread::new();
        let of_space = kept_with(KeyboardImplementation::HandyKeys, |settings| {
            settings.hold_keys[0].shortcut = "space".to_string();
        });
        thread.control.runner.kept = appending(|_| appends, of_space);
        for phase in [TapThroughPhase::Pressed, TapThroughPhase::Held] {
            assert!(thread.control.runner.held.is_empty(), "{phase:?}");
            let input = InputEvent {
                binding_id: "start".to_string(),
                hotkey_string: "space".to_string(),
                is_pressed: true,
                hold_threshold: Duration::from_millis(300),
                external: None,
                received_at: thread.now,
                roles: Default::default(),
            };
            thread.take(Some(Command::TapThrough { input, phase }));
        }
        assert_eq!(thread.control.runner.holds(), [Some(appends)]);
    }
}

/// No exit began a service's dictation: the profile in front says it, also
/// where its keys are the same.
#[test]
fn a_service_s_dictation_holds_back_what_is_typed_as_the_profile_in_front() {
    let mut thread = Thread::new();
    for (appends, layer) in [(true, "default"), (false, "other"), (true, "default")] {
        thread.control.runner.kept = appending(|_| appends, kept(|_| {}));
        thread.control.runner.layer = layer;
        thread.take(Some(Command::WorkflowChanged));
        let binding_id = "transcribe".to_string();
        thread.take(Some(Command::StartLocked { binding_id }));
        assert_eq!(thread.control.runner.holds(), [Some(appends)]);
        thread.control.runner.held.clear();
        thread.take(Some(Command::Finish { end: None }));
        thread.worked();
    }
}

/// What is typed for a dictation begins with the key that asks for it, also
/// where its recording waits until the one before is worked through, and where
/// it shows only once that key is held.
#[test]
fn what_is_typed_is_a_dictation_s_from_the_press_of_its_key_on() {
    let just_after =
        |since: Instant, press: Instant| since >= press && since < press + Duration::from_millis(1);
    let mut thread = Thread::new();
    thread.tap();
    thread.tap();
    let press = thread.now + Duration::from_millis(100);
    thread.tap();
    assert_eq!(thread.control.runner.held.len(), 1, "it waits");
    thread.worked();
    let Some(Some(Some(since))) = thread.control.runner.held.pop() else {
        panic!("it holds back what is typed");
    };
    assert!(just_after(since, press), "{:?}", since - press);

    let mut thread = Thread::new();
    thread.control.runner.kept = kept_with(KeyboardImplementation::HandyKeys, |settings| {
        settings.hold_keys[0].shortcut = "space".to_string();
    });
    let press = thread.now;
    for phase in [TapThroughPhase::Pressed, TapThroughPhase::Held] {
        let input = InputEvent {
            binding_id: "start".to_string(),
            hotkey_string: "space".to_string(),
            is_pressed: true,
            hold_threshold: Duration::from_millis(300),
            external: None,
            received_at: press,
            roles: Default::default(),
        };
        thread.take(Some(Command::TapThrough { input, phase }));
    }
    let Some(Some(Some(since))) = thread.control.runner.held.pop() else {
        panic!("it holds back what is typed");
    };
    assert!(just_after(since, press), "{:?}", since - press);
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

/// Nobody chose against what was typed where no exit of the workflow ended the
/// recording: a service, the overlay's button, a microphone that closed.
#[test]
fn what_was_typed_is_dropped_only_through_an_exit_that_lacks_the_step() {
    type Ends = fn(&mut Thread);
    let ways: [(&str, Ends); 4] = [
        ("its key", Thread::tap),
        ("a service", |thread| {
            thread.take(Some(Command::Finish { end: None }))
        }),
        ("the microphone closed", |thread| {
            thread.control.runner.open = false;
            thread.take(None);
        }),
        ("escape", |thread| thread.take(Some(Command::Cancel))),
    ];
    for (way, ends) in ways {
        let factory = || kept(|_| {});
        for (name, workflow, lacks) in [
            ("every end has it", factory(), false),
            (
                "this one lacks it",
                appending(|exit| !on_its_key(exit), factory()),
                true,
            ),
            ("none has it", appending(|_| false, factory()), false),
        ] {
            let mut thread = Thread::new();
            thread.control.runner.kept = workflow;
            let before = thread.now;
            thread.tap();
            let recording = thread.now;
            ends(&mut thread);
            let app = &thread.control.runner;
            assert!(!app.open, "{way}, {name}: it ended");
            let dropped = usize::from(lacks && way == "its key");
            assert_eq!(app.dropped.len(), dropped, "{way}, {name}");
            for (since, until) in &app.dropped {
                assert!(before < *since && *since < recording, "from the start");
                assert!(recording < *until && *until < thread.now, "to the end");
            }
        }
    }
}

/// There is no text to append it to, so it goes where it was typed, at once
/// (`typed_keys::Keeper::on_cancelled`).
#[test]
fn a_recording_an_exit_discards_drops_nothing_that_was_typed() {
    let mut thread = Thread::new();
    // Held alone, and let go too soon.
    thread.control.runner.kept = kept(|settings| settings.start_keys.clear());
    for is_pressed in [true, false] {
        thread.edge(KEY, is_pressed, thread.now + Duration::from_millis(100));
        thread.take(None);
    }
    let app = &thread.control.runner;
    assert_eq!(app.did, ["start", "discard"]);
    assert!(app.kept.holds_typed() && app.dropped.is_empty());
}

/// It began in a profile that appends what was typed at every end. Where the
/// other one never holds anything back, its ends say nothing about it either.
#[test]
fn the_profile_a_recording_ends_in_says_what_becomes_of_what_was_typed() {
    let lacks = appending(|exit| !on_its_key(exit), kept(|_| {}));
    for (other, dropped) in [(appending(|_| false, kept(|_| {})), 0), (lacks, 1)] {
        let mut thread = Thread::new();
        thread.tap();
        thread.control.runner.kept = other;
        thread.control.runner.layer = "other";
        thread.take(Some(Command::WorkflowChanged));
        thread.tap();
        let app = &thread.control.runner;
        assert_eq!((app.did.len(), app.dropped.len()), (2, dropped));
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
