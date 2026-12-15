//! A key DanyWhere sends after a dictation's text (`own_keys`) never ends,
//! cancels or instructs the next recording, which may have begun while
//! that text still went in; the person's own press of the same key does.
//! Run on the real coordinator thread with the fake executor of
//! `tests.rs`; each edge goes through [`OwnKeys::is_own`] first, as the
//! app's shortcut handler sends it (`shortcut::handler`).

use super::*;
use crate::append_text::AppendKey;
use crate::own_keys::{Edge, OwnKeys, RETURN_WITHIN};

const SEND: &str = "send";
const INSTRUCT: &str = "instruct";

fn send() -> EndChoice {
    EndChoice::Key(SEND.into())
}

/// What a shortcut with `combination` is: an end shortcut, the cancel
/// shortcut or an instruction shortcut.
#[derive(Clone, Copy)]
enum Shortcut {
    End,
    Cancel,
    Instruction,
}

/// A press and release of `shortcut`'s `combination`, as the app's
/// handler hands them on: an edge DanyWhere sent itself goes nowhere.
fn pressed(run: &Running, own: &OwnKeys, shortcut: Shortcut, combination: &str) {
    for (edge, is_pressed) in [(Edge::Down, true), (Edge::Up, false)] {
        if own.is_own(combination, edge, Instant::now()) {
            continue;
        }
        match shortcut {
            Shortcut::End if is_pressed => run.coordinator.finish_with_end_key(SEND),
            Shortcut::Cancel if is_pressed => run.coordinator.cancel(),
            Shortcut::Instruction => run.coordinator.send_instruction_key(
                INSTRUCT,
                is_pressed,
                Duration::from_millis(400),
                Instant::now(),
            ),
            Shortcut::End | Shortcut::Cancel => {}
        }
    }
}

/// Dictation A ended with its end shortcut and its paste thread puts its
/// text in; dictation B was started meanwhile and records.
fn b_records_while_a_goes_in() -> Running {
    let run = running(&[(TRANSCRIBE, SEND)], &[]);
    run.toggle_press();
    assert_eq!(run.next(4), locked_start(), "A records");
    run.coordinator.finish_with_end_key(SEND);
    assert_eq!(run.next(3), stopped(send(), true), "A ended");
    run.coordinator.inserting();
    run.flow_finished();
    std::thread::sleep(AFTER_DEBOUNCE);
    run.toggle_press();
    assert_eq!(run.next(4), locked_start(), "B records");
    run
}

/// A's paste thread sends `key` after A's text, now.
fn a_sends(own: &OwnKeys, key: AppendKey) {
    own.sending(key).went_out(Instant::now());
}

/// B goes on recording: nothing was stopped, cancelled or cut.
fn b_goes_on(run: &Running, what: &str) {
    assert_eq!(run.next(0), vec![], "{what}: B goes on recording");
    assert!(run.cancellings().is_empty(), "{what}: nothing cancelled");
    assert!(
        matches!(run.settled_phase(), DictationPhase::Recording { .. }),
        "{what}: B records"
    );
}

#[test]
fn the_auto_submit_enter_of_dictation_a_does_not_end_dictation_b() {
    let own = OwnKeys::new();
    let run = b_records_while_a_goes_in();
    a_sends(&own, AppendKey::Enter);
    pressed(&run, &own, Shortcut::End, "enter");
    b_goes_on(&run, "A's Enter");
    run.coordinator.inserted();
}

/// Every key an end shortcut can send, as both backends name its
/// combination.
const KEYS: [(AppendKey, &[&str]); 5] = [
    (AppendKey::Enter, &["enter", "Enter"]),
    (AppendKey::ShiftEnter, &["shift+enter", "shift+Enter"]),
    (AppendKey::CtrlEnter, &["ctrl+enter", "control+Enter"]),
    (AppendKey::CmdEnter, &["command+enter", "super+Enter"]),
    (AppendKey::Tab, &["tab", "Tab"]),
];

#[test]
fn no_key_dictation_a_sends_ends_dictation_b() {
    for (key, combinations) in KEYS {
        for combination in combinations {
            let own = OwnKeys::new();
            let run = b_records_while_a_goes_in();
            a_sends(&own, key);
            pressed(&run, &own, Shortcut::End, combination);
            b_goes_on(&run, &format!("{key:?} on an end shortcut {combination}"));
        }
    }
}

#[test]
fn no_key_dictation_a_sends_cancels_dictation_b() {
    for (key, combinations) in KEYS {
        let combination = combinations[0];
        let own = OwnKeys::new();
        let run = b_records_while_a_goes_in();
        a_sends(&own, key);
        pressed(&run, &own, Shortcut::Cancel, combination);
        b_goes_on(&run, &format!("{key:?} on the cancel shortcut"));
    }
}

#[test]
fn no_key_dictation_a_sends_instructs_dictation_b() {
    for (key, combinations) in KEYS {
        let combination = combinations[0];
        let own = OwnKeys::new();
        let run = b_records_while_a_goes_in();
        a_sends(&own, key);
        pressed(&run, &own, Shortcut::Instruction, combination);
        b_goes_on(&run, &format!("{key:?} on an instruction shortcut"));
    }
}

#[test]
fn the_persons_enter_right_after_dictation_as_ends_dictation_b() {
    let own = OwnKeys::new();
    let run = b_records_while_a_goes_in();
    a_sends(&own, AppendKey::Enter);
    pressed(&run, &own, Shortcut::End, "enter");
    pressed(&run, &own, Shortcut::End, "enter");
    assert_eq!(
        run.next(3),
        stopped(send(), true),
        "the second Enter is the person's"
    );
}

#[test]
fn the_persons_tab_right_after_dictation_as_tab_cancels_dictation_b() {
    let own = OwnKeys::new();
    let run = b_records_while_a_goes_in();
    a_sends(&own, AppendKey::Tab);
    pressed(&run, &own, Shortcut::Cancel, "tab");
    pressed(&run, &own, Shortcut::Cancel, "tab");
    let did = run.next(1);
    assert!(
        did.contains(&Did::Phase(RecordingPhase::Cancelled)),
        "{did:?}"
    );
}

#[test]
fn a_key_that_never_came_back_does_not_swallow_the_persons_enter_later() {
    let own = OwnKeys::new();
    let run = b_records_while_a_goes_in();
    // A's Enter went out, and no shortcut heard it.
    a_sends(&own, AppendKey::Enter);
    std::thread::sleep(RETURN_WITHIN + Duration::from_millis(50));
    pressed(&run, &own, Shortcut::End, "enter");
    assert_eq!(run.next(3), stopped(send(), true), "the person's Enter");
}

#[test]
fn without_a_key_sent_an_end_shortcut_ends_as_before() {
    let own = OwnKeys::new();
    let run = b_records_while_a_goes_in();
    pressed(&run, &own, Shortcut::End, "enter");
    assert_eq!(run.next(3), stopped(send(), true));
}

// DanyWhere's own key reaches the application while the next recording
// goes on, on every backend and system: a key with the mark passes
// handy-keys on macOS and Windows, handy-keys on Linux never hears it, and
// a key Tauri's shortcut took goes out once the recording is over, into
// the window it was meant for.

use crate::append_text::KeyPlatform;
use crate::own_keys::{heard_by, Held, KeySender, Reach};
use crate::settings::KeyboardImplementation;

/// Every backend on every system it runs on.
const SYSTEMS: [(KeyboardImplementation, KeyPlatform); 6] = [
    (KeyboardImplementation::HandyKeys, KeyPlatform::Macos),
    (KeyboardImplementation::HandyKeys, KeyPlatform::Windows),
    (KeyboardImplementation::HandyKeys, KeyPlatform::Linux),
    (KeyboardImplementation::Tauri, KeyPlatform::Macos),
    (KeyboardImplementation::Tauri, KeyPlatform::Windows),
    (KeyboardImplementation::Tauri, KeyPlatform::Linux),
];

/// A press and release of a shortcut registered only while a recording
/// runs, as the app's handler hands them on.
fn pressed_in_recording(run: &Running, own: &OwnKeys, shortcut: Shortcut, combination: &str) {
    for (edge, is_pressed) in [(Edge::Down, true), (Edge::Up, false)] {
        if own.is_own_in_recording(combination, edge, Instant::now()) {
            continue;
        }
        match shortcut {
            Shortcut::End if is_pressed => run.coordinator.finish_with_end_key(SEND),
            Shortcut::Cancel if is_pressed => run.coordinator.cancel(),
            Shortcut::Instruction => run.coordinator.send_instruction_key(
                INSTRUCT,
                is_pressed,
                Duration::from_millis(400),
                Instant::now(),
            ),
            Shortcut::End | Shortcut::Cancel => {}
        }
    }
}

/// The system a key DanyWhere sends meets, as each backend takes keys on
/// each system: handy-keys' event tap and hook let a key with its mark
/// pass, handy-keys on Linux reads the keyboards' devices, which Enigo's
/// keys never pass, and the system hands Tauri's shortcut every key with
/// its combination.
struct Desktop<'a> {
    implementation: KeyboardImplementation,
    platform: KeyPlatform,
    run: &'a Running,
    own: &'a OwnKeys,
    /// The recording's shortcuts registered now.
    registered: Vec<(Shortcut, &'static str)>,
    window: Option<String>,
    /// What reached the application in front.
    app: Vec<AppendKey>,
}

impl<'a> Desktop<'a> {
    fn new(
        (implementation, platform): (KeyboardImplementation, KeyPlatform),
        run: &'a Running,
        own: &'a OwnKeys,
        registered: &[(Shortcut, &'static str)],
    ) -> Self {
        Self {
            implementation,
            platform,
            run,
            own,
            registered: registered.to_vec(),
            window: Some("chat window".into()),
            app: Vec::new(),
        }
    }

    fn hears(&self, marked: bool) -> bool {
        match (self.implementation, self.platform) {
            (KeyboardImplementation::HandyKeys, KeyPlatform::Linux) => false,
            (KeyboardImplementation::HandyKeys, _) => !marked,
            (KeyboardImplementation::Tauri, _) => true,
            (KeyboardImplementation::None, _) => false,
        }
    }

    fn reach(&self) -> Reach {
        Reach::of(self.implementation, self.platform)
    }

    /// Dictation A's paste thread sends `key` after A's text.
    fn a_sends(&mut self, key: AppendKey) {
        let own = self.own.clone();
        own.send(&[key], self.reach(), self, Duration::ZERO)
            .expect("sent");
    }

    /// The person presses the end shortcut's `combination`.
    fn person_presses(&mut self, combination: &str) {
        match self
            .registered
            .iter()
            .find(|(_, registered)| *registered == combination)
        {
            Some((shortcut, _)) => pressed_in_recording(self.run, self.own, *shortcut, combination),
            None => panic!("the person presses a registered shortcut"),
        }
    }

    /// The recording is over and its shortcuts are gone: what the app
    /// does then with the keys its shortcuts took.
    fn recording_over(&mut self) {
        self.registered.clear();
        let held = self
            .own
            .after_recording(self.window.as_deref(), Instant::now());
        let keys: Vec<AppendKey> = held
            .into_iter()
            .filter_map(|held| match held {
                Held::Send(key) => Some(key),
                _ => None,
            })
            .collect();
        let own = self.own.clone();
        own.send(&keys, self.reach(), self, Duration::ZERO)
            .expect("sent");
    }
}

impl KeySender for Desktop<'_> {
    fn press(&mut self, key: AppendKey, marked: bool) -> Result<(), String> {
        let taker = self
            .registered
            .iter()
            .find(|(_, combination)| heard_by(combination, key))
            .copied()
            .filter(|_| self.hears(marked));
        match taker {
            Some((shortcut, combination)) => {
                pressed_in_recording(self.run, self.own, shortcut, combination)
            }
            None => self.app.push(key),
        }
        Ok(())
    }

    fn front_window(&mut self) -> Option<String> {
        self.window.clone()
    }
}

/// Whether `implementation` lets DanyWhere's key reach the application at
/// once while a shortcut has its combination.
fn at_once(implementation: KeyboardImplementation) -> bool {
    implementation == KeyboardImplementation::HandyKeys
}

#[test]
fn a_s_auto_submit_enter_reaches_the_application_and_b_goes_on() {
    for system in SYSTEMS {
        let own = OwnKeys::new();
        let run = b_records_while_a_goes_in();
        let mut desktop = Desktop::new(system, &run, &own, &[(Shortcut::End, "enter")]);
        desktop.a_sends(AppendKey::Enter);
        b_goes_on(&run, &format!("{system:?}"));
        if at_once(system.0) {
            assert_eq!(desktop.app, vec![AppendKey::Enter], "{system:?}: at once");
        } else {
            assert_eq!(desktop.app, vec![], "{system:?}: held while B records");
        }
        // B ends with the person's Enter; A's Enter has reached the
        // application once, whatever the system.
        desktop.person_presses("enter");
        assert_eq!(run.next(3), stopped(send(), true), "{system:?}: B ended");
        desktop.recording_over();
        assert_eq!(desktop.app, vec![AppendKey::Enter], "{system:?}: once");
    }
}

#[test]
fn every_key_a_sends_reaches_the_application_and_b_goes_on() {
    // One system of each reach: every key on an end shortcut, and Enter on
    // the other shortcuts of a recording.
    let systems = [SYSTEMS[0], SYSTEMS[2], SYSTEMS[4]];
    let cases = KEYS
        .iter()
        .map(|(key, combinations)| (*key, combinations[0], Shortcut::End))
        .chain([
            (AppendKey::Enter, "enter", Shortcut::Cancel),
            (AppendKey::Enter, "enter", Shortcut::Instruction),
        ]);
    let cases: Vec<_> = cases.collect();
    for system in systems {
        for &(key, combination, shortcut) in &cases {
            let own = OwnKeys::new();
            let run = b_records_while_a_goes_in();
            let mut desktop = Desktop::new(system, &run, &own, &[(shortcut, combination)]);
            desktop.a_sends(key);
            b_goes_on(&run, &format!("{system:?}, {key:?} on {combination}"));
            desktop.recording_over();
            assert_eq!(desktop.app, vec![key], "{system:?}, {key:?}");
        }
    }
}

#[test]
fn the_persons_enter_in_the_same_moment_ends_b_and_is_not_sent_on() {
    for system in SYSTEMS {
        let own = OwnKeys::new();
        let run = b_records_while_a_goes_in();
        let mut desktop = Desktop::new(system, &run, &own, &[(Shortcut::End, "enter")]);
        desktop.a_sends(AppendKey::Enter);
        desktop.person_presses("enter");
        assert_eq!(
            run.next(3),
            stopped(send(), true),
            "{system:?}: the person's Enter ends B"
        );
        desktop.recording_over();
        assert_eq!(
            desktop.app,
            vec![AppendKey::Enter],
            "{system:?}: A's Enter only, the person's isn't sent on"
        );
    }
}

#[test]
fn without_a_recording_a_s_enter_goes_to_the_application_at_once() {
    for system in SYSTEMS {
        let own = OwnKeys::new();
        let run = running(&[(TRANSCRIBE, SEND)], &[]);
        let mut desktop = Desktop::new(system, &run, &own, &[]);
        desktop.a_sends(AppendKey::Enter);
        assert_eq!(desktop.app, vec![AppendKey::Enter], "{system:?}");
        assert_eq!(
            own.after_recording(Some("chat window"), Instant::now()),
            vec![],
            "{system:?}: nothing held"
        );
        // A key Tauri's shortcut could take waits for a recording that
        // starts within `RETURN_WITHIN`, as before; the others can't come
        // back.
        let waits = Reach::of(system.0, system.1) == Reach::Taken;
        assert_eq!(
            own.is_own_in_recording("enter", Edge::Down, Instant::now()),
            waits,
            "{system:?}: whether the person's next Enter counts as A's"
        );
    }
}

#[test]
fn with_another_end_shortcut_a_s_enter_goes_to_the_application_at_once() {
    for system in SYSTEMS {
        let own = OwnKeys::new();
        let run = b_records_while_a_goes_in();
        let mut desktop = Desktop::new(system, &run, &own, &[(Shortcut::End, "ctrl+space")]);
        desktop.a_sends(AppendKey::Enter);
        assert_eq!(desktop.app, vec![AppendKey::Enter], "{system:?}");
        b_goes_on(&run, &format!("{system:?}"));
        desktop.person_presses("ctrl+space");
        assert_eq!(run.next(3), stopped(send(), true), "{system:?}: B ended");
        desktop.recording_over();
        assert_eq!(desktop.app, vec![AppendKey::Enter], "{system:?}: once");
    }
}

#[test]
fn a_s_enter_held_for_b_is_not_sent_into_another_window() {
    for system in SYSTEMS {
        let own = OwnKeys::new();
        let run = b_records_while_a_goes_in();
        let mut desktop = Desktop::new(system, &run, &own, &[(Shortcut::End, "enter")]);
        desktop.a_sends(AppendKey::Enter);
        desktop.window = Some("another window".into());
        desktop.person_presses("enter");
        assert_eq!(run.next(3), stopped(send(), true), "{system:?}: B ended");
        desktop.recording_over();
        let expected = if at_once(system.0) {
            vec![AppendKey::Enter]
        } else {
            vec![]
        };
        assert_eq!(desktop.app, expected, "{system:?}");
    }
}
