//! A sentence typed with keys that are hold shortcuts on their own (Space,
//! Return, ⇧ Space, as a user has them) and with the factory's keys,
//! through the coordinator's own thread, with the log kept on Trace
//! (`log_capture`). The runner logs what the app's executor
//! (`src-tauri/src/coordinator_effects.rs`) logs and starts secretly with
//! the core's own start (`dictation_start::start_secretly`), whose
//! microphone logs as the recorder does when it opens and closes; the test's
//! thread logs what `shortcut::handy_keys` logs of the library's reports.

use super::*;

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use log::{debug, info, trace};

use crate::app_profiles::OverlayProfile;
use crate::append_text::KeyPlatform;
use crate::decode_policy::VadPolicy;
use crate::delivery::InputSourceHold;
use crate::dictation_start::{
    discard_secret_start, start_secretly, Microphone, MicrophoneFailure, ProfileStart,
    RecordingReadiness, SecretStart, StartModel, StartNotice, StartOverlay, StartPorts,
    StartProfile, StartReport, StartSession,
};
use crate::end_keys::{EndChoice, EndKey};
use crate::insertion::InputMethod;
use crate::key_combo::registration::{key_registration, KeyRegistration};
use crate::profiles::{Profile, ProfileValues};
use crate::settings::{get_default_settings, AppSettings, KeyboardImplementation, PostProcessMode};
use crate::start_keys::{Roles, StartKey};
use crate::transcription_coordinator::{
    Cancelling, DecidedBy, DictationPhase, EffectRunner, RecordingPhase, TranscriptionCoordinator,
};
use crate::workflow::{Kept, KeptWorkflows};

/// The application the person types into; a profile of its own.
const EDITOR: &str = "com.example.editor";

fn end(id: &str, shortcut: &str, append_text: &str, post_processes: bool) -> EndKey {
    EndKey {
        id: id.to_string(),
        shortcut: shortcut.to_string(),
        append_text: append_text.to_string(),
        post_processes,
        ..EndKey::default()
    }
}

/// A user's keys (`workflow/tests/users_keys.rs`): Space, ⇧ Space and
/// Return are hold shortcuts on their own.
fn users_keys() -> ProfileValues {
    let mut values = ProfileValues::from_settings(&get_default_settings());
    values.post_process_mode = PostProcessMode::WithInstructionKey;
    values.start_keys = vec![StartKey {
        id: "start".to_string(),
        shortcut: "ctrl+space".to_string(),
    }];
    values.hold_keys = vec![
        end("hold_ctrl_space", "ctrl+space", " {Enter}", false),
        end("hold_space", "space", " {Enter}", true),
        end("hold_shift_space", "shift+space", " {Shift+Enter}", true),
        end("hold_return", "return", "\\n\\n", true),
        end("hold_ctrl_return", "ctrl+return", "{Enter}", true),
    ];
    values.end_keys = vec![
        end("space", "space", " ", true),
        end("return", "return", "{Enter}", true),
    ];
    values.instruction_keys = vec![end("tab", "tab", " ", false)];
    values
}

/// A new installation's keys on `platform`.
fn factory_keys(platform: KeyPlatform) -> ProfileValues {
    let mut values = ProfileValues::from_settings(&get_default_settings());
    values.start_keys = crate::start_keys::factory_start_keys_on(platform);
    values.hold_keys = crate::start_keys::factory_hold_keys_on(platform);
    values.end_keys = crate::end_keys::factory_end_keys_on(platform);
    values
}

/// Settings with `values` as the defaults and as the profile of
/// [`EDITOR`], which the profile is chosen by.
fn settings_with(values: &ProfileValues) -> AppSettings {
    let mut settings = crate::app_profiles::with_values(&get_default_settings(), Some(values));
    let mut profile = Profile::new("profile_1795300000001", "Editor", values.clone());
    profile.apps = vec![EDITOR.to_string()];
    settings.profiles.push(profile);
    settings.profile_auto_by_app = true;
    settings
}

/// "Hallo Welt, das ist ein Test.↩Neue Zeile⇧␣Ist gut.↩", key by key.
const SENTENCE: [&str; 50] = [
    "shift+h",
    "a",
    "l",
    "l",
    "o",
    "space",
    "shift+w",
    "e",
    "l",
    "t",
    "comma",
    "space",
    "d",
    "a",
    "s",
    "space",
    "i",
    "s",
    "t",
    "space",
    "e",
    "i",
    "n",
    "space",
    "shift+t",
    "e",
    "s",
    "t",
    "period",
    "return",
    "shift+n",
    "e",
    "u",
    "e",
    "space",
    "shift+z",
    "e",
    "i",
    "l",
    "e",
    "shift+space",
    "shift+i",
    "s",
    "t",
    "space",
    "g",
    "u",
    "t",
    "period",
    "return",
];

/// The registered binding `combo` reaches with `values` on `platform` with
/// handy-keys, and whether it is a tap-through key; `None`: nothing is
/// registered on it, and the library reports nothing.
fn registered(
    values: &ProfileValues,
    platform: KeyPlatform,
    combo: &str,
) -> Option<(String, bool)> {
    crate::start_keys::bindings_to_register(&values.start_keys, &values.hold_keys)
        .into_iter()
        .filter(|binding| crate::key_sides::identical_press(&binding.current_binding, combo))
        .find_map(|binding| {
            let registration = key_registration(
                &binding.id,
                &binding.current_binding,
                platform,
                KeyboardImplementation::HandyKeys,
            );
            registration
                .registers()
                .then(|| (binding.id, registration == KeyRegistration::TapThrough))
        })
}

/// What the runner tells the test.
#[derive(Debug, Clone, PartialEq)]
enum Told {
    Roles,
    /// The workflow was asked for so many times, once for each report where
    /// the rules decide.
    Asked(u32),
    Phase(DictationPhase),
}

/// The app's executor as far as it logs (`coordinator_effects::AppEffects`):
/// its lines, and the core's start with ports that log as the app's do.
struct Runner {
    ports: Arc<Ports>,
    platform: KeyPlatform,
    kept: KeptWorkflows,
    asked: u32,
    secret: Option<SecretStart>,
    told: Sender<(ThreadId, Told)>,
}

impl Runner {
    fn tell(&self, told: Told) {
        let _ = self.told.send((std::thread::current().id(), told));
    }

    fn drop_secret_silently(&mut self) {
        if let Some(secret) = self.secret.take() {
            let ports = Arc::clone(&self.ports);
            discard_secret_start(secret, &ports.start_ports());
        }
        self.ports.cancel_recording();
    }
}

impl EffectRunner for Runner {
    fn start(&mut self, _binding_id: &str, _hotkey: &str) -> bool {
        true
    }

    fn stop(&mut self, binding_id: &str, _hotkey: &str, _end: &EndChoice) {
        if self.secret.is_some() {
            debug!("Stop of '{binding_id}' while it was secret: shown first");
            self.reveal(binding_id);
        }
        self.ports.cancel_recording();
    }

    fn discard(&mut self, binding_id: &str) {
        debug!("Discarding the recording of '{binding_id}'");
        if self.secret.is_some() {
            self.drop_secret_silently();
        }
    }

    fn phase(&mut self, _phase: RecordingPhase) {}

    fn phase_changed(&mut self, from: DictationPhase, to: DictationPhase) {
        debug!("Dictation phase {from:?} -> {to:?}");
        self.tell(Told::Phase(to));
    }

    fn cancel(&mut self, _cancelling: &Cancelling) {}

    fn roles(&mut self, binding_id: &str) -> Roles {
        self.tell(Told::Roles);
        crate::start_keys::roles_now(&self.ports.settings, Some(EDITOR), binding_id)
    }

    fn workflow(&mut self) -> Option<Arc<Kept>> {
        self.asked += 1;
        self.tell(Told::Asked(self.asked));
        let settings = &self.ports.settings;
        let library = KeyboardImplementation::HandyKeys;
        Some(self.kept.of(settings, self.platform, library))
    }

    fn start_secret(&mut self, binding_id: &str, _hotkey: &str) -> bool {
        if self.secret.is_some() {
            debug!("A secret start was left behind; dropped");
            self.drop_secret_silently();
        }
        let ports = Arc::clone(&self.ports);
        self.secret = Some(start_secretly(binding_id, &ports.start_ports(), true));
        true
    }

    fn reveal(&mut self, binding_id: &str) -> bool {
        // The rest of a start (`dictation_start::reveal_dictation`) logs
        // as any start does; here only that it came.
        self.secret.take();
        info!("Recording of '{binding_id}' shows");
        true
    }

    fn discard_secret(&mut self, binding_id: &str) {
        debug!("Tap of '{binding_id}': its secret recording is dropped");
        self.drop_secret_silently();
    }
}

/// The ports of a dictation's start: the profile of the application in
/// front, chosen as the app chooses it; a microphone that logs as the
/// recorder does when it opens and closes.
struct Ports {
    settings: AppSettings,
    /// The microphone's readiness signal, kept while it records.
    ready: Mutex<Option<Sender<()>>>,
}

impl Ports {
    fn start_ports(self: &Arc<Self>) -> StartPorts<'_> {
        StartPorts {
            profile: self.as_ref(),
            model: self.as_ref(),
            microphone: Arc::clone(self) as Arc<dyn Microphone>,
            report: Arc::clone(self) as Arc<dyn StartReport>,
            session: self.as_ref(),
        }
    }

    /// `AudioRecordingManager::cancel_recording` with the factory's
    /// `lazy_stream_close` off.
    fn cancel_recording(&self) {
        if self.ready.lock().unwrap().take().is_some() {
            debug!("Microphone stream stopped");
        }
    }
}

impl StartProfile for Ports {
    fn begin(&self) -> ProfileStart {
        let choice = crate::app_profiles::choose_at_start(&self.settings, Some(EDITOR));
        ProfileStart::new(&self.settings, choice)
    }
    fn end(&self) {}
}

impl StartModel for Ports {
    fn initiate_load(&self, _model: &str) -> bool {
        false
    }
    fn loaded(&self) -> Option<String> {
        None
    }
    fn files(&self, _model: &str) -> Result<(), String> {
        Ok(())
    }
    fn through_server(
        &self,
        _model: &str,
    ) -> Option<Result<(), crate::server_dictation::ServerNeeded>> {
        None
    }
    fn streams(&self, _model: &str) -> bool {
        false
    }
    fn start_stream(&self, _settings: &AppSettings) {}
    fn cancel_stream(&self) {}
}

impl Microphone for Ports {
    fn preload_vad_in_background(&self) {}
    fn try_start(
        &self,
        binding_id: &str,
        _vad_policy: VadPolicy,
        _own_values: Option<ProfileValues>,
    ) -> Result<RecordingReadiness, MicrophoneFailure> {
        // The recorder's lines of a microphone it opens for a recording.
        trace!("Microphone stream already active");
        debug!("device resolve: no mic configured -> system default");
        debug!("mic stream breakdown: total=41ms resolve=2ms open=39ms");
        info!("Microphone stream initialized in 41ms");
        debug!("Recording requested for binding {binding_id}");
        let (ready, receiver) = mpsc::channel();
        *self.ready.lock().unwrap() = Some(ready);
        Ok(RecordingReadiness::new(receiver, 1))
    }
    fn readiness_current(&self, _generation: u64) -> bool {
        true
    }
    fn is_recording(&self) -> bool {
        self.ready.lock().unwrap().is_some()
    }
    fn raise_input_level(&self, _generation: u64) {}
}

impl StartReport for Ports {
    fn profile(
        &self,
        _settings: &AppSettings,
        _shown: Option<OverlayProfile>,
        _run: crate::server_sign::SignRun<'_>,
    ) {
    }
    fn context_bubble(&self, _sends: bool) {}
    fn collected_context(&self, _goes: crate::collected_pill::Goes) {}
    fn overlay(&self, _overlay: StartOverlay) {}
    fn ready(&self) {}
    fn start_sound(&self, _settings: &AppSettings) -> bool {
        false
    }
    fn mute(&self) {}
    fn unmute(&self) {}
    fn lift_mute(&self) {}
    fn put_mute_back(&self) {}
    fn notice(&self, _notice: StartNotice) {}
}

impl StartSession for Ports {
    fn begin(&self) {}
    fn prime_title_query(&self, _settings: &AppSettings) {}
    fn warm_up(&self, _settings: &AppSettings, _post_process: bool) {}
    fn input_method(&self) -> Arc<dyn InputMethod> {
        Arc::new(crate::insertion::testing::FakeInputMethod::new(
            false,
            Err(crate::insertion::InsertFailure::NotAdded),
            |_| {},
        ))
    }
    fn keep_input_source(&self, _hold: InputSourceHold) {}
}

/// The coordinator with [`Runner`] for `values`, the thread it runs on and
/// what its runner tells.
struct Typing {
    who: DecidedBy,
    /// How many reports the coordinator got.
    reports: std::cell::Cell<u32>,
    values: ProfileValues,
    platform: KeyPlatform,
    coordinator: TranscriptionCoordinator,
    told: Receiver<(ThreadId, Told)>,
    thread: Option<ThreadId>,
    /// How many lines this thread had logged before.
    mine_before: usize,
}

impl Typing {
    /// With `who` deciding what a key does.
    fn new(who: DecidedBy, values: ProfileValues, platform: KeyPlatform) -> Self {
        crate::log_capture::start();
        let (tell, told) = mpsc::channel();
        let ports = Arc::new(Ports {
            settings: settings_with(&values),
            ready: Mutex::new(None),
        });
        // Worked out at the app's start, before any press.
        let kept = KeptWorkflows::default();
        kept.of(&ports.settings, platform, KeyboardImplementation::HandyKeys);
        let coordinator = TranscriptionCoordinator::decided_by(
            who,
            Runner {
                ports,
                platform,
                kept,
                asked: 0,
                secret: None,
                told: tell,
            },
        );
        Self {
            who,
            reports: Default::default(),
            values,
            platform,
            coordinator,
            told,
            thread: None,
            mine_before: crate::log_capture::mine().len(),
        }
    }

    /// Waits until the runner told `what`.
    fn wait_for(&mut self, what: Told) {
        self.wait_until(|told| *told == what, &format!("{what:?}"));
    }

    /// Waits until the runner told what `wanted` takes.
    fn wait_until(&mut self, wanted: impl Fn(&Told) -> bool, what: &str) {
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let (thread, told) = self
                .told
                .recv_timeout(left)
                .unwrap_or_else(|_| panic!("the coordinator never told {what}"));
            self.thread = Some(thread);
            if wanted(&told) {
                return;
            }
        }
    }

    /// The library's report `phase` on the tap-through press of
    /// `binding_id`, as `shortcut::handy_keys` hands it on.
    fn report(&self, binding_id: &str, combo: &str, phase: TapThroughPhase) {
        if key_event_logged(Some(phase)) {
            debug!("handy-keys event: binding={binding_id}, hotkey={combo}, state={phase:?}");
        }
        self.reports.set(self.reports.get() + 1);
        let now = std::time::Instant::now();
        self.coordinator
            .send_tap_through(binding_id, combo, phase, now);
    }

    /// Waits until the coordinator's thread took the press reported last.
    fn wait_for_the_press(&mut self) {
        self.wait_for(match self.who {
            DecidedBy::Rules => Told::Asked(self.reports.get()),
            _ => Told::Roles,
        });
    }

    /// Types `keys`, each down and up before the next; what reaches the
    /// coordinator is what handy-keys reports of the keys registered.
    /// How many presses it reported.
    fn type_keys(&mut self, keys: &[&str]) -> usize {
        let mut reported = 0;
        for combo in keys {
            let Some((binding_id, tap_through)) = registered(&self.values, self.platform, combo)
            else {
                continue;
            };
            assert!(tap_through, "{combo} would work a dictation, not type");
            self.report(&binding_id, combo, TapThroughPhase::Pressed);
            self.wait_for_the_press();
            self.report(&binding_id, combo, TapThroughPhase::Tapped);
            reported += 1;
        }
        reported
    }

    /// Lets the coordinator's thread get through everything sent so far:
    /// one more press, whose step comes after them, and which stays
    /// undecided.
    fn settle(&mut self) {
        let tap_through = SENTENCE
            .iter()
            .find_map(|combo| registered(&self.values, self.platform, combo));
        if let Some((binding_id, _)) = tap_through {
            self.report(&binding_id, "space", TapThroughPhase::Pressed);
            self.wait_for_the_press();
        }
    }

    /// The lines of the coordinator's thread and of this one.
    fn lines(&self) -> Vec<(log::Level, String)> {
        let mut lines: Vec<_> = crate::log_capture::mine_with_level()
            .into_iter()
            .skip(self.mine_before)
            .collect();
        if let Some(thread) = self.thread {
            lines.extend(crate::log_capture::of(thread));
        }
        lines
    }
}

/// Whoever decides what a key does.
const DECIDERS: [DecidedBy; 3] = [
    DecidedBy::Coordinator,
    DecidedBy::CoordinatorBesideRules,
    DecidedBy::Rules,
];

#[test]
fn a_typed_sentence_leaves_no_line_on_any_level() {
    for who in DECIDERS {
        a_typed_sentence_leaves_no_line(who);
    }
}

fn a_typed_sentence_leaves_no_line(who: DecidedBy) {
    for (keys, values, platform) in [
        ("the user's", users_keys(), KeyPlatform::Macos),
        (
            "the factory's",
            factory_keys(KeyPlatform::Macos),
            KeyPlatform::Macos,
        ),
        ("the user's", users_keys(), KeyPlatform::Windows),
        (
            "the factory's",
            factory_keys(KeyPlatform::Windows),
            KeyPlatform::Windows,
        ),
        ("the user's", users_keys(), KeyPlatform::Linux),
        (
            "the factory's",
            factory_keys(KeyPlatform::Linux),
            KeyPlatform::Linux,
        ),
    ] {
        let mut typing = Typing::new(who, values, platform);
        let reported = typing.type_keys(&SENTENCE);
        typing.settle();
        let lines = typing.lines();
        assert!(
            lines.is_empty(),
            "{who:?}, {keys} keys on {platform:?}: {reported} presses reported, lines: {lines:#?}"
        );
        if keys == "the user's" && platform == KeyPlatform::Macos {
            assert_eq!(
                reported, 10,
                "Space ×7, ⇧ Space and Return ×2 are hold shortcuts"
            );
        }
    }
}

#[test]
fn a_sentence_typed_while_a_dictation_is_processed_adds_no_line() {
    for who in DECIDERS {
        a_sentence_typed_meanwhile_adds_no_line(who);
    }
}

fn a_sentence_typed_meanwhile_adds_no_line(who: DecidedBy) {
    let run = |sentence: &[&str]| {
        let mut typing = Typing::new(who, users_keys(), KeyPlatform::Macos);
        // Space held: a dictation; let go, it is processed.
        typing.report("hold_key:hold_space", "space", TapThroughPhase::Pressed);
        typing.report("hold_key:hold_space", "space", TapThroughPhase::Held);
        typing.wait_for(Told::Phase(DictationPhase::Recording {
            locked: false,
            shown: true,
        }));
        typing.report("hold_key:hold_space", "space", TapThroughPhase::Released);
        typing.wait_until(
            |told| matches!(told, Told::Phase(DictationPhase::Processing { .. })),
            "processing",
        );
        typing.type_keys(sentence);
        typing.coordinator.notify_processing_finished();
        typing.wait_for(Told::Phase(DictationPhase::Idle));
        typing
            .lines()
            .into_iter()
            .map(
                |(level, line)| match line.split_once(" ms after the press: ") {
                    // How long after its press a line came varies.
                    Some((_, rest)) => format!("[{level}] {HELD_MARK} … {rest}"),
                    None => format!("[{level}] {line}"),
                },
            )
            .collect::<Vec<_>>()
    };
    let without = run(&[]);
    let with = run(&SENTENCE);
    assert!(!without.is_empty(), "the dictation itself is in the log");
    assert_eq!(with, without, "{who:?}: the sentence typed meanwhile");
}

#[test]
fn a_press_that_is_a_hold_writes_out_what_was_held_in_its_order() {
    for who in DECIDERS {
        a_hold_writes_out_what_was_held(who);
    }
}

fn a_hold_writes_out_what_was_held(who: DecidedBy) {
    let mut typing = Typing::new(who, users_keys(), KeyPlatform::Macos);
    typing.report("hold_key:hold_space", "space", TapThroughPhase::Pressed);
    typing.wait_for(Told::Phase(DictationPhase::Recording {
        locked: false,
        shown: false,
    }));
    typing.report("hold_key:hold_space", "space", TapThroughPhase::Held);
    typing.wait_for(Told::Phase(DictationPhase::Recording {
        locked: false,
        shown: true,
    }));
    let theirs: Vec<String> = typing
        .thread
        .map(crate::log_capture::of)
        .unwrap_or_default()
        .into_iter()
        .map(|(_, line)| line)
        .collect();
    let at = |text: &str| {
        theirs
            .iter()
            .position(|line| line.contains(text))
            .unwrap_or_else(|| panic!("no line with {text:?} in {theirs:#?}"))
    };
    // The secret phase is published before the start or after it,
    // depending on the version; held, it is written out all the same.
    at("Dictation phase Idle -> Recording { locked: false, shown: false }");
    let order = [
        at("Dictation into com.example.editor uses profile"),
        at("Microphone stream initialized in 41ms"),
        at("Secret start for 'hold_key:hold_space': microphone open"),
        at("Recording of 'hold_key:hold_space' shows"),
    ];
    assert!(order.windows(2).all(|two| two[0] < two[1]), "{theirs:#?}");
    assert!(
        crate::log_capture::mine().iter().any(|line| line
            == "handy-keys event: binding=hold_key:hold_space, hotkey=space, state=Held"),
        "the hold's report"
    );
}

/// Space and Return, held back both, Return pressed before Space is up: the
/// library says that Space was a tap behind the press that made it one.
fn return_over_space(typing: &mut Typing) {
    let (space, enter) = ("hold_key:hold_space", "hold_key:hold_return");
    typing.report(space, "space", TapThroughPhase::Pressed);
    typing.wait_for_the_press();
    typing.report(enter, "return", TapThroughPhase::Pressed);
    typing.report(space, "space", TapThroughPhase::Tapped);
}

#[test]
fn two_keys_typed_over_each_other_leave_no_line() {
    let mut typing = Typing::new(DecidedBy::Rules, users_keys(), KeyPlatform::Macos);
    for _ in 0..3 {
        return_over_space(&mut typing);
        typing.report("hold_key:hold_return", "return", TapThroughPhase::Tapped);
    }
    typing.settle();
    let lines = typing.lines();
    assert!(lines.is_empty(), "{lines:#?}");
}

/// The same while the last dictation is worked on, where a start waits.
#[test]
fn keys_typed_over_each_other_while_a_start_waits_leave_no_line() {
    let mut typing = Typing::new(DecidedBy::Rules, users_keys(), KeyPlatform::Macos);
    let (space, enter) = ("hold_key:hold_space", "hold_key:hold_return");
    typing.report(space, "space", TapThroughPhase::Pressed);
    typing.report(space, "space", TapThroughPhase::Held);
    typing.report(space, "space", TapThroughPhase::Released);
    let at_work = |told: &Told| matches!(told, Told::Phase(DictationPhase::Processing { .. }));
    typing.wait_until(at_work, "that a dictation is worked on");
    let of = |typing: &Typing, name: &str| {
        let lines = typing.lines().into_iter();
        let lines: Vec<String> = lines.map(|(_, line)| line).collect();
        lines.into_iter().filter(|line| line.contains(name)).count()
    };
    return_over_space(&mut typing);
    // Its first press came after everything the last dictation logged.
    let before = of(&typing, "");
    for _ in 0..3 {
        typing.report(enter, "return", TapThroughPhase::Tapped);
        return_over_space(&mut typing);
    }
    typing.wait_for_the_press();
    assert_eq!(of(&typing, ""), before, "{:#?}", typing.lines());
    // Held, that key's dictation has its lines, and none of the typed one.
    let spaces = of(&typing, "space");
    typing.report(enter, "return", TapThroughPhase::Held);
    typing.coordinator.notify_processing_finished();
    let shown = DictationPhase::Recording {
        locked: false,
        shown: true,
    };
    typing.wait_for(Told::Phase(shown));
    typing.coordinator.cancel();
    typing.wait_for(Told::Phase(DictationPhase::Idle));
    assert!(of(&typing, "") > before);
    assert_eq!(of(&typing, "space"), spaces, "{:#?}", typing.lines());
}

#[test]
fn a_dictation_that_begins_over_a_typed_key_has_its_lines_and_none_of_that_key() {
    let shown = |locked| {
        Told::Phase(DictationPhase::Recording {
            locked,
            shown: true,
        })
    };
    // Held back itself, and shown once held.
    let mut held = Typing::new(DecidedBy::Rules, users_keys(), KeyPlatform::Macos);
    return_over_space(&mut held);
    held.report("hold_key:hold_return", "return", TapThroughPhase::Held);
    held.wait_for(shown(false));
    // Not held back: it shows with its press.
    let mut values = users_keys();
    values.start_keys[0].shortcut = "f5".to_string();
    let mut started = Typing::new(DecidedBy::Rules, values, KeyPlatform::Macos);
    started.report("hold_key:hold_space", "space", TapThroughPhase::Pressed);
    started.wait_for_the_press();
    let (hold, now) = (Duration::from_millis(300), Instant::now());
    let binding = "start_key:start";
    started
        .coordinator
        .send_input(binding, "f5", true, hold, now);
    started.report("hold_key:hold_space", "space", TapThroughPhase::Tapped);
    started.wait_for(shown(true));
    let begins = [
        (
            held,
            "Secret start for 'hold_key:hold_return': microphone open",
        ),
        (started, "-> Recording { locked: true, shown: true }"),
    ];
    for (mut typing, begins) in begins {
        typing.coordinator.cancel();
        typing.wait_for(Told::Phase(DictationPhase::Idle));
        let lines = typing.lines();
        let has = |text: &str| lines.iter().any(|(_, line)| line.contains(text));
        assert!(has(begins), "{begins}: {lines:#?}");
        assert!(!has("space"), "{lines:#?}");
    }
}

#[test]
fn a_warning_or_an_error_is_never_held() {
    begin();
    assert!(holds(Level::Trace));
    assert!(holds(Level::Debug));
    assert!(holds(Level::Info));
    assert!(!holds(Level::Warn));
    assert!(!holds(Level::Error));
    forget();
    assert!(!holds(Level::Trace));
}

#[test]
fn only_a_tap_through_press_that_is_a_hold_is_logged_as_it_comes() {
    assert!(
        key_event_logged(None),
        "a combination that works a dictation"
    );
    assert!(key_event_logged(Some(TapThroughPhase::Held)));
    assert!(key_event_logged(Some(TapThroughPhase::Released)));
    assert!(!key_event_logged(Some(TapThroughPhase::Pressed)));
    assert!(!key_event_logged(Some(TapThroughPhase::Tapped)));
}

#[test]
fn a_line_written_out_says_how_long_after_the_press_it_came() {
    crate::log_capture::start();
    begin();
    debug!("a line of the secret start");
    write_out();
    let mine = crate::log_capture::mine();
    let line = mine
        .iter()
        .find(|line| line.contains("a line of the secret start"))
        .expect("written out");
    assert!(line.starts_with(HELD_MARK), "{line}");
    assert!(line.contains(" ms after the press: "), "{line}");
}

#[test]
fn a_hold_that_lost_its_end_is_written_out_after_its_longest() {
    crate::log_capture::start();
    let before = crate::log_capture::mine().len();
    begin();
    debug!("a line of a press whose end never came");
    write_out_if_older(Instant::now());
    assert_eq!(crate::log_capture::mine().len(), before, "still held");
    write_out_if_older(Instant::now() + LONGEST_HOLD + Duration::from_millis(1));
    assert!(!holding());
    assert!(crate::log_capture::mine()
        .iter()
        .skip(before)
        .any(|line| line.ends_with("a line of a press whose end never came")));
}
