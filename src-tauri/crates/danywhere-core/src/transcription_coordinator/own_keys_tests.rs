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
            Shortcut::End => run.end_edge(SEND, is_pressed, Instant::now()),
            Shortcut::Cancel if is_pressed => run.coordinator.cancel(),
            Shortcut::Instruction => run.coordinator.send_instruction_key(
                INSTRUCT,
                combination,
                is_pressed,
                Duration::from_millis(400),
                Instant::now(),
            ),
            Shortcut::Cancel => {}
        }
    }
}

/// Dictation A ended with its end shortcut and its paste thread puts its
/// text in; dictation B was started meanwhile and records. `shortcut` has
/// `combination`.
fn b_records_while_a_goes_in(shortcut: Shortcut, combination: &str) -> Running {
    let run = running(&[], &[]);
    run.settings(|settings| match shortcut {
        Shortcut::End => {
            settings.end_keys.retain(|end| end.id != SEND);
            settings.end_keys.push(end(SEND, combination));
        }
        Shortcut::Instruction => {
            settings.instruction_keys = vec![end(INSTRUCT, combination)];
        }
        // No key of the workflow.
        Shortcut::Cancel => {}
    });
    run.toggle_press();
    assert_eq!(run.next(4), locked_start(), "A records");
    run.end_key(SEND);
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
    let run = b_records_while_a_goes_in(Shortcut::End, "enter");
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
            let run = b_records_while_a_goes_in(Shortcut::End, combination);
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
        let run = b_records_while_a_goes_in(Shortcut::Cancel, combination);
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
        let run = b_records_while_a_goes_in(Shortcut::Instruction, combination);
        a_sends(&own, key);
        pressed(&run, &own, Shortcut::Instruction, combination);
        b_goes_on(&run, &format!("{key:?} on an instruction shortcut"));
    }
}

#[test]
fn the_persons_enter_right_after_dictation_as_ends_dictation_b() {
    let own = OwnKeys::new();
    let run = b_records_while_a_goes_in(Shortcut::End, "enter");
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
    let run = b_records_while_a_goes_in(Shortcut::Cancel, "tab");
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
    let run = b_records_while_a_goes_in(Shortcut::End, "enter");
    // A's Enter went out, and no shortcut heard it.
    a_sends(&own, AppendKey::Enter);
    std::thread::sleep(RETURN_WITHIN + Duration::from_millis(50));
    pressed(&run, &own, Shortcut::End, "enter");
    assert_eq!(run.next(3), stopped(send(), true), "the person's Enter");
}

#[test]
fn without_a_key_sent_an_end_shortcut_ends_as_before() {
    let own = OwnKeys::new();
    let run = b_records_while_a_goes_in(Shortcut::End, "enter");
    pressed(&run, &own, Shortcut::End, "enter");
    assert_eq!(run.next(3), stopped(send(), true));
}

// DanyWhere's own key reaches the application while the next recording
// goes on, on every backend and system, at once: a key with the mark
// passes handy-keys on macOS and Windows, handy-keys on Linux never hears
// it, and Tauri's shortcuts on its combination step aside for its moment.

use std::cell::RefCell;

use crate::append_text::KeyPlatform;
use crate::key_combo::keys_here::KeysHere;
use crate::own_keys::{
    heard_by, FrontWindow, Heard, KeySender, Pace, Reach, StepAside, Unsent, Why,
};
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

/// An edge of `shortcut`'s `combination` at `at`, as the app's handler
/// hands it on (`shortcut::handler`): DanyWhere's own goes nowhere, and one
/// a shortcut took from the application is told. Whether it was the
/// person's.
fn handed_on(
    run: &Running,
    own: &OwnKeys,
    shortcut: Shortcut,
    combination: &str,
    is_pressed: bool,
    at: Instant,
    taken: &mut Vec<AppendKey>,
) {
    let edge = if is_pressed { Edge::Down } else { Edge::Up };
    match own.heard(combination, edge, at) {
        Heard::Persons => {}
        Heard::Own => return,
        Heard::OwnTaken(key) => {
            taken.push(key);
            return;
        }
    }
    match shortcut {
        Shortcut::End => run.end_edge(SEND, is_pressed, at),
        Shortcut::Cancel if is_pressed => run.coordinator.cancel(),
        Shortcut::Instruction => run.coordinator.send_instruction_key(
            INSTRUCT,
            combination,
            is_pressed,
            Duration::from_millis(400),
            at,
        ),
        Shortcut::Cancel => {}
    }
}

/// The system a key DanyWhere sends meets, as each backend takes keys on
/// each system: handy-keys' event tap and hook let a key with its mark
/// pass, handy-keys on Linux reads the keyboards' devices, which Enigo's
/// keys never pass, and the system hands Tauri's shortcut every key with
/// its combination, unless it stepped aside.
struct Desktop<'a> {
    implementation: KeyboardImplementation,
    platform: KeyPlatform,
    run: &'a Running,
    own: &'a OwnKeys,
    state: RefCell<State>,
}

#[derive(Default)]
struct State {
    /// The recording's shortcuts registered now.
    registered: Vec<(Shortcut, &'static str)>,
    /// Those taken off for the moment of a key.
    aside: Vec<(Shortcut, &'static str)>,
    /// Whether the recording still runs, so its shortcuts come back.
    recording: bool,
    /// Whether the shortcuts can step aside now.
    stuck: bool,
    /// What the person does in the moment of DanyWhere's key.
    in_the_moment: Option<Moment>,
    /// What reached the application in front: DanyWhere's keys, and the
    /// person's presses as "person: <combination>".
    app: Vec<String>,
    /// DanyWhere's keys a shortcut took from the application.
    taken: Vec<AppendKey>,
    /// How often the shortcuts stepped aside.
    moments: usize,
    /// The window in front; `None` for the chat A's text went into.
    front: Option<&'static str>,
    /// How many more times a modifier key is held when asked.
    held: usize,
}

#[derive(Clone, Copy)]
enum Moment {
    /// The person presses this combination.
    Presses(&'static str),
    /// The recording ends.
    RecordingEnds,
    /// The person brings another window to the front (⌘Tab, Alt+Tab).
    SwitchesTo(&'static str),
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
            state: RefCell::new(State {
                registered: registered.to_vec(),
                recording: !registered.is_empty(),
                ..State::default()
            }),
        }
    }

    /// Its keyboard, which isn't read.
    fn here(&self) -> KeysHere {
        KeysHere::new(self.platform, self.implementation, None)
    }

    fn hears(&self, marked: bool) -> bool {
        match (self.implementation, self.platform) {
            (KeyboardImplementation::HandyKeys, KeyPlatform::Linux) => false,
            (KeyboardImplementation::HandyKeys, _) => !marked,
            (KeyboardImplementation::Tauri, _) => true,
            (KeyboardImplementation::None, _) => false,
        }
    }

    /// Dictation A's paste thread sends `keys` after A's text.
    fn a_sends(&self, keys: &[AppendKey]) -> Result<(), Unsent> {
        self.own.send(
            keys,
            Keys(self).front_window(),
            &mut Keys(self),
            &mut Aside(self),
            Pace::WORKER,
        )
    }

    /// The person presses and releases `combination` at `at`.
    fn person_presses(&self, combination: &'static str, at: Instant) {
        let shortcut = self
            .state
            .borrow()
            .registered
            .iter()
            .find(|(_, registered)| *registered == combination)
            .map(|(shortcut, _)| *shortcut);
        match shortcut {
            Some(shortcut) => {
                let mut taken = Vec::new();
                for is_pressed in [true, false] {
                    handed_on(
                        self.run,
                        self.own,
                        shortcut,
                        combination,
                        is_pressed,
                        at,
                        &mut taken,
                    );
                }
                self.state.borrow_mut().taken.extend(taken);
            }
            None => self
                .state
                .borrow_mut()
                .app
                .push(format!("person: {combination}")),
        }
    }

    fn app(&self) -> Vec<String> {
        self.state.borrow().app.clone()
    }

    fn registered(&self) -> Vec<&'static str> {
        let state = self.state.borrow();
        state.registered.iter().map(|(_, c)| *c).collect()
    }
}

/// The desktop as the key's sender.
struct Keys<'d, 'a>(&'d Desktop<'a>);

impl KeySender for Keys<'_, '_> {
    fn keys_here(&mut self) -> KeysHere {
        self.0.here()
    }

    fn reach(&mut self) -> Reach {
        Reach::of(self.0.implementation, self.0.platform)
    }

    fn front_window(&mut self) -> Option<FrontWindow> {
        let front = self.0.state.borrow().front.unwrap_or("chat");
        Some(FrontWindow::named(front))
    }

    fn can_mark(&mut self) -> bool {
        // Enigo marks a key on macOS and Windows; Linux has no mark.
        self.0.platform != KeyPlatform::Linux
    }

    fn press(&mut self, key: AppendKey, marked: bool) -> Result<(), String> {
        let desktop = self.0;
        let taker = desktop
            .state
            .borrow()
            .registered
            .iter()
            .find(|(_, combination)| heard_by(combination, key, &desktop.here()))
            .copied()
            .filter(|_| desktop.hears(marked));
        match taker {
            Some((shortcut, combination)) => {
                let mut taken = Vec::new();
                let now = Instant::now();
                for is_pressed in [true, false] {
                    handed_on(
                        desktop.run,
                        desktop.own,
                        shortcut,
                        combination,
                        is_pressed,
                        now,
                        &mut taken,
                    );
                }
                desktop.state.borrow_mut().taken.extend(taken);
            }
            None => desktop.state.borrow_mut().app.push(format!("{key:?}")),
        }
        Ok(())
    }

    fn modifiers_held(&mut self) -> bool {
        let mut state = self.0.state.borrow_mut();
        let held = state.held > 0;
        state.held = state.held.saturating_sub(1);
        held
    }

    fn held_modifiers_join(&mut self) -> bool {
        true
    }

    fn pause(&mut self, _time: Duration) {
        let moment = self.0.state.borrow_mut().in_the_moment.take();
        match moment {
            Some(Moment::Presses(combination)) => {
                self.0.person_presses(combination, Instant::now())
            }
            Some(Moment::RecordingEnds) => {
                let mut state = self.0.state.borrow_mut();
                state.recording = false;
                state.registered.clear();
            }
            Some(Moment::SwitchesTo(window)) => self.0.state.borrow_mut().front = Some(window),
            None => {}
        }
    }
}

/// The desktop's shortcuts stepping aside.
struct Aside<'d, 'a>(&'d Desktop<'a>);

impl StepAside for Aside<'_, '_> {
    fn take_off(&mut self, key: AppendKey) -> Result<bool, String> {
        let here = self.0.here();
        let mut state = self.0.state.borrow_mut();
        if state.stuck {
            return Err("the registrations are busy".into());
        }
        state.moments += 1;
        let (off, on): (Vec<_>, Vec<_>) = state
            .registered
            .iter()
            .partition(|(_, combination)| heard_by(combination, key, &here));
        state.registered = on;
        let in_the_way = !off.is_empty();
        state.aside.extend(off);
        Ok(in_the_way)
    }

    fn put_back(&mut self) {
        let mut state = self.0.state.borrow_mut();
        let aside = std::mem::take(&mut state.aside);
        if state.recording {
            state.registered.extend(aside);
        }
    }
}

/// Later than a key DanyWhere sent can come back.
fn after_the_moment() -> Instant {
    Instant::now() + RETURN_WITHIN + Duration::from_millis(1)
}

#[test]
fn a_s_auto_submit_enter_reaches_the_application_and_b_goes_on() {
    for system in SYSTEMS {
        let own = OwnKeys::new();
        let run = b_records_while_a_goes_in(Shortcut::End, "enter");
        let desktop = Desktop::new(system, &run, &own, &[(Shortcut::End, "enter")]);
        assert_eq!(desktop.a_sends(&[AppendKey::Enter]), Ok(()), "{system:?}");
        assert_eq!(desktop.app(), vec!["Enter"], "{system:?}: at once");
        b_goes_on(&run, &format!("{system:?}"));
        assert_eq!(
            desktop.registered(),
            vec!["enter"],
            "{system:?}: B's Enter is back"
        );
        assert_eq!(desktop.state.borrow().taken, vec![], "{system:?}");
    }
}

#[test]
fn every_key_a_sends_reaches_the_application_and_b_goes_on() {
    let cases: Vec<_> = KEYS
        .iter()
        .map(|(key, combinations)| (*key, combinations[0], Shortcut::End))
        .chain([
            (AppendKey::Enter, "enter", Shortcut::Cancel),
            (AppendKey::Enter, "enter", Shortcut::Instruction),
        ])
        .collect();
    for system in SYSTEMS {
        let space = AppendKey::sent_as("space", system.1, false).unwrap();
        let space = (space, "space", Shortcut::End);
        for &(key, combination, shortcut) in cases.iter().chain([&space]) {
            let own = OwnKeys::new();
            let run = b_records_while_a_goes_in(shortcut, combination);
            let desktop = Desktop::new(system, &run, &own, &[(shortcut, combination)]);
            desktop.a_sends(&[key]).unwrap();
            b_goes_on(&run, &format!("{system:?}, {key:?} on {combination}"));
            assert_eq!(
                desktop.app(),
                vec![format!("{key:?}")],
                "{system:?}, {key:?}"
            );
            assert_eq!(
                desktop.registered(),
                vec![combination],
                "{system:?}, {key:?}"
            );
        }
    }
}

#[test]
fn only_a_taken_key_has_its_shortcuts_step_aside() {
    for system in SYSTEMS {
        let own = OwnKeys::new();
        let run = b_records_while_a_goes_in(Shortcut::End, "enter");
        let desktop = Desktop::new(system, &run, &own, &[(Shortcut::End, "enter")]);
        desktop.a_sends(&[AppendKey::Enter]).unwrap();
        let taken = Reach::of(system.0, system.1) == Reach::Taken;
        assert_eq!(
            desktop.state.borrow().moments,
            usize::from(taken),
            "{system:?}"
        );
    }
}

#[test]
fn the_persons_enter_after_the_moment_ends_b_and_is_not_sent_on() {
    for system in SYSTEMS {
        let own = OwnKeys::new();
        let run = b_records_while_a_goes_in(Shortcut::End, "enter");
        let desktop = Desktop::new(system, &run, &own, &[(Shortcut::End, "enter")]);
        desktop.a_sends(&[AppendKey::Enter]).unwrap();
        desktop.person_presses("enter", after_the_moment());
        assert_eq!(
            run.next(3),
            stopped(send(), true),
            "{system:?}: the person's Enter ends B"
        );
        assert_eq!(
            desktop.app(),
            vec!["Enter"],
            "{system:?}: A's Enter only, the person's isn't sent on"
        );
        assert_eq!(desktop.state.borrow().taken, vec![], "{system:?}");
    }
}

#[test]
fn the_persons_enter_in_the_moment_itself_goes_to_the_application() {
    // The price of the step aside, on the systems that need it: a press of
    // the person's while the shortcut is off is the application's.
    for system in SYSTEMS {
        if Reach::of(system.0, system.1) != Reach::Taken {
            continue;
        }
        let own = OwnKeys::new();
        let run = b_records_while_a_goes_in(Shortcut::End, "enter");
        let desktop = Desktop::new(system, &run, &own, &[(Shortcut::End, "enter")]);
        desktop.state.borrow_mut().in_the_moment = Some(Moment::Presses("enter"));
        desktop.a_sends(&[AppendKey::Enter]).unwrap();
        assert_eq!(desktop.app(), vec!["Enter", "person: enter"], "{system:?}");
        b_goes_on(&run, &format!("{system:?}"));
        assert_eq!(desktop.registered(), vec!["enter"], "{system:?}");
    }
}

#[test]
fn the_shortcuts_stay_off_when_the_recording_ended_in_the_moment() {
    for system in SYSTEMS {
        if Reach::of(system.0, system.1) != Reach::Taken {
            continue;
        }
        let own = OwnKeys::new();
        let run = b_records_while_a_goes_in(Shortcut::End, "enter");
        let desktop = Desktop::new(system, &run, &own, &[(Shortcut::End, "enter")]);
        desktop.state.borrow_mut().in_the_moment = Some(Moment::RecordingEnds);
        desktop.a_sends(&[AppendKey::Enter]).unwrap();
        assert_eq!(desktop.app(), vec!["Enter"], "{system:?}");
        assert_eq!(desktop.registered(), Vec::<&str>::new(), "{system:?}");
    }
}

#[test]
fn a_key_whose_shortcuts_cant_step_aside_is_not_sent_and_b_goes_on() {
    for system in SYSTEMS {
        let own = OwnKeys::new();
        let run = b_records_while_a_goes_in(Shortcut::End, "enter");
        let desktop = Desktop::new(system, &run, &own, &[(Shortcut::End, "enter")]);
        desktop.state.borrow_mut().stuck = true;
        let sent = desktop.a_sends(&[AppendKey::Enter]);
        b_goes_on(&run, &format!("{system:?}"));
        if Reach::of(system.0, system.1) == Reach::Taken {
            assert_eq!(
                sent,
                Err(Unsent {
                    keys: vec![AppendKey::Enter],
                    why: Why::ShortcutsStay("the registrations are busy".into())
                }),
                "{system:?}"
            );
            assert_eq!(
                desktop.app(),
                Vec::<String>::new(),
                "{system:?}: not sent at all"
            );
            assert_eq!(desktop.registered(), vec!["enter"], "{system:?}");
            // Nothing waits for it: the person's Enter is the person's.
            desktop.person_presses("enter", Instant::now());
            assert_eq!(run.next(3), stopped(send(), true), "{system:?}");
        } else {
            assert_eq!(sent, Ok(()), "{system:?}");
            assert_eq!(desktop.app(), vec!["Enter"], "{system:?}");
        }
    }
}

#[test]
fn without_a_recording_a_s_enter_goes_to_the_application_at_once() {
    for system in SYSTEMS {
        let own = OwnKeys::new();
        let run = running(&[(TRANSCRIBE, SEND)], &[]);
        let desktop = Desktop::new(system, &run, &own, &[]);
        desktop.a_sends(&[AppendKey::Enter]).unwrap();
        assert_eq!(desktop.app(), vec!["Enter"], "{system:?}");
        assert_eq!(desktop.registered(), Vec::<&str>::new(), "{system:?}");
        assert!(
            !own.is_own("enter", Edge::Down, after_the_moment()),
            "{system:?}: the person's next Enter is the person's"
        );
    }
}

#[test]
fn with_another_end_shortcut_a_s_enter_goes_to_the_application_at_once() {
    for system in SYSTEMS {
        let own = OwnKeys::new();
        let run = b_records_while_a_goes_in(Shortcut::End, "ctrl+space");
        let desktop = Desktop::new(system, &run, &own, &[(Shortcut::End, "ctrl+space")]);
        desktop.a_sends(&[AppendKey::Enter]).unwrap();
        assert_eq!(desktop.app(), vec!["Enter"], "{system:?}");
        b_goes_on(&run, &format!("{system:?}"));
        assert_eq!(
            desktop.registered(),
            vec!["ctrl+space"],
            "{system:?}: untouched"
        );
        desktop.person_presses("ctrl+space", Instant::now());
        assert_eq!(run.next(3), stopped(send(), true), "{system:?}: B ended");
        assert_eq!(desktop.app(), vec!["Enter"], "{system:?}: once");
    }
}

#[test]
fn a_taken_key_that_comes_back_all_the_same_ends_nothing_and_is_told() {
    // The second line of defence: a shortcut that came back too early (a
    // registration nobody took off) takes A's Enter after all.
    let own = OwnKeys::new();
    let run = b_records_while_a_goes_in(Shortcut::End, "enter");
    let system = (KeyboardImplementation::Tauri, KeyPlatform::Windows);
    let desktop = Desktop::new(system, &run, &own, &[(Shortcut::End, "enter")]);
    struct Stays;
    impl StepAside for Stays {
        fn take_off(&mut self, _: AppendKey) -> Result<bool, String> {
            // It says it took B's Enter off.
            Ok(true)
        }
        fn put_back(&mut self) {}
    }
    own.send(
        &[AppendKey::Enter],
        Keys(&desktop).front_window(),
        &mut Keys(&desktop),
        &mut Stays,
        Pace::WORKER,
    )
    .unwrap();
    b_goes_on(&run, "A's Enter taken");
    assert_eq!(desktop.state.borrow().taken, vec![AppendKey::Enter]);
    assert_eq!(desktop.app(), Vec::<String>::new());
    desktop.person_presses("enter", Instant::now());
    assert_eq!(run.next(3), stopped(send(), true), "the person's Enter");
}

#[test]
fn a_s_enter_never_lands_in_a_window_the_person_switched_to() {
    // The person holds ⌘ after A's paste and switches to the mail with ⌘Tab
    // while A's Enter waits for the modifier to go up.
    for system in SYSTEMS {
        let own = OwnKeys::new();
        let run = b_records_while_a_goes_in(Shortcut::End, "enter");
        let desktop = Desktop::new(system, &run, &own, &[(Shortcut::End, "enter")]);
        {
            let mut state = desktop.state.borrow_mut();
            state.held = 2;
            state.in_the_moment = Some(Moment::SwitchesTo("mail"));
        }
        assert_eq!(
            desktop.a_sends(&[AppendKey::Enter]),
            Err(Unsent {
                keys: vec![AppendKey::Enter],
                why: Why::WindowChanged
            }),
            "{system:?}"
        );
        assert_eq!(desktop.app(), Vec::<String>::new(), "{system:?}: not sent");
        b_goes_on(&run, &format!("{system:?}"));
        assert_eq!(desktop.registered(), vec!["enter"], "{system:?}");
        desktop.person_presses("enter", after_the_moment());
        assert_eq!(
            run.next(3),
            stopped(send(), true),
            "{system:?}: the person's Enter ends B"
        );
    }
}

#[test]
fn without_a_wait_a_s_enter_goes_out_whatever_the_window_in_front_is_named() {
    // A's paste opened a list of suggestions, a window of its own in front
    // (Chrome's address bar); no shortcut on Enter, no modifier held.
    for system in SYSTEMS {
        let own = OwnKeys::new();
        let run = running(&[(TRANSCRIBE, SEND)], &[]);
        let desktop = Desktop::new(system, &run, &own, &[]);
        desktop.state.borrow_mut().front = Some("suggestions");
        assert_eq!(
            own.send(
                &[AppendKey::Enter],
                Some(FrontWindow::named("chat")),
                &mut Keys(&desktop),
                &mut Aside(&desktop),
                Pace::WORKER,
            ),
            Ok(()),
            "{system:?}"
        );
        assert_eq!(desktop.app(), vec!["Enter"], "{system:?}");
    }
}
