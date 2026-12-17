//! Sequences of keys through today's coordinator and through the workflow
//! `workflow::from_lists` makes of the same lists: both have to come to the
//! same starts, instructions, discards and ends, with the same steps. The
//! sequences are those of `instruction_tests.rs`, of the reviews of the
//! workflow (2026-12-17) and some thousands made at random with a fixed
//! seed, as the keys come from the keyboard library with handy-keys on
//! Windows and on macOS, where a hold shortcut alone reaches the app in
//! front at a short press (the library's reports on it are played here as
//! handy-keys makes them, `TapThroughPhase`). The places where the workflow
//! differs from today on purpose are tests of their own.

use super::*;
use crate::append_text::KeyPlatform;
use crate::end_keys::{resolve, EndKey};
use crate::key_combo::registration::{key_registration, KeyRegistration};
use crate::profiles::ProfileValues;
use crate::settings::{KeyboardImplementation, PostProcessMode};
use crate::start_keys::StartKey;
use crate::workflow::tests::sequences::{play, Key, Player};
use crate::workflow::{Action, Step, REST, TOGGLE, TOGGLE_POST_PROCESS};

const HOLD_MS: u64 = 300;

/// What a sequence came to, one entry per thing that happened.
#[derive(Debug, Clone, PartialEq)]
enum Did {
    Start,
    StartSecret,
    Reveal,
    Instruction,
    Discard,
    End(Vec<Step>),
}

fn entry(id: &str, shortcut: &str, append_text: &str, post_processes: bool) -> EndKey {
    EndKey {
        id: id.to_string(),
        shortcut: shortcut.to_string(),
        append_text: append_text.to_string(),
        post_processes,
        ..EndKey::default()
    }
}

/// ⌃Space starts and holds; ⌃⇧Space holds alone; ⌃Space, ⌃⇧Space and ⇧↩
/// end; ⇥ goes on to the instruction (and so ⌃⇥ and ⌃⇧⇥ with a hold key's
/// modifiers).
fn values() -> ProfileValues {
    let mut values = ProfileValues::from_settings(&crate::settings::get_default_settings());
    values.post_process_mode = PostProcessMode::WithInstructionKey;
    values.start_keys = vec![StartKey {
        id: "start".to_string(),
        shortcut: "ctrl+space".to_string(),
    }];
    values.hold_keys = vec![
        entry("hold_post", "ctrl+space", "{Enter}", true),
        entry("hold_direct", "ctrl+shift+space", " ", false),
    ];
    values.end_keys = vec![
        entry("press", "ctrl+space", " ", true),
        entry("no_space", "ctrl+shift+space", "", false),
        entry("send", "shift+return", "{Shift+Enter}", true),
    ];
    values.instruction_keys = vec![entry("tab", "tab", " ", false)];
    values
}

/// On macOS: the keys of [`values`] and Space and ↩ as hold keys alone,
/// whose short press reaches the app in front, and ↩ as an end.
fn mac_values() -> ProfileValues {
    let mut values = values();
    values
        .hold_keys
        .push(entry("hold_space", "space", " {Enter}", true));
    values
        .hold_keys
        .push(entry("hold_return", "return", "\\n\\n", true));
    values
        .end_keys
        .push(entry("return", "return", "{Enter}", true));
    values
}

/// What a combination is to today's coordinator, as `shortcut::profile_sync`
/// registers it.
#[derive(Clone)]
enum Binding {
    /// A start or hold shortcut, with whether its short press reaches the
    /// app in front.
    Dictation(String, bool),
    End(String),
    Instruction(String),
}

/// A tap-through press handy-keys holds back.
struct HeldBack {
    combo: &'static str,
    id: String,
    since: u64,
    held: bool,
}

/// Today's coordinator with the keys of `values` registered, and handy-keys'
/// reports on a tap-through press.
struct Today {
    values: ProfileValues,
    platform: KeyPlatform,
    state: CoordinatorState,
    t0: Instant,
    /// The start and hold shortcuts, registered all along.
    always: Vec<(String, Binding)>,
    /// The ends and instruction keys, registered during a recording.
    during: Vec<(String, Binding)>,
    held_back: Option<HeldBack>,
    /// The releases whose grace window runs, until when.
    grace_until: Option<u64>,
    instruction: bool,
    secret: bool,
    did: Vec<Did>,
}

/// Registrations by their combination.
type Registered = Vec<(String, Binding)>;

/// The registrations of `values` on `platform`, as `shortcut::profile_sync`
/// makes them: the start and hold shortcuts, then the ends and instruction
/// keys a recording adds where nothing has their combination yet.
fn registrations(values: &ProfileValues, platform: KeyPlatform) -> (Registered, Registered) {
    let always: Registered =
        crate::start_keys::bindings_to_register(&values.start_keys, &values.hold_keys)
            .into_iter()
            .filter_map(|binding| {
                let registration = key_registration(
                    &binding.id,
                    &binding.current_binding,
                    platform,
                    KeyboardImplementation::HandyKeys,
                );
                registration.registers().then(|| {
                    (
                        binding.current_binding,
                        Binding::Dictation(binding.id, registration == KeyRegistration::TapThrough),
                    )
                })
            })
            .collect();
    let mut wanted: Vec<(String, Binding)> = values
        .end_keys
        .iter()
        .filter(|end| !end.shortcut.trim().is_empty())
        .map(|end| (end.shortcut.clone(), Binding::End(end.id.clone())))
        .collect();
    for key in &values.instruction_keys {
        wanted.push((key.shortcut.clone(), Binding::Instruction(key.id.clone())));
    }
    for key in &values.instruction_keys {
        for binding in crate::instruction_keys::bindings_while_holding_on(
            std::slice::from_ref(key),
            &values.hold_keys,
            platform,
        ) {
            wanted.push((
                binding.current_binding,
                Binding::Instruction(key.id.clone()),
            ));
        }
    }
    let mut during: Vec<(String, Binding)> = Vec::new();
    if platform != KeyPlatform::Linux {
        for (combo, binding) in wanted {
            let taken = always
                .iter()
                .chain(during.iter())
                .any(|(taken, _)| crate::key_sides::same_press(taken, &combo));
            if !taken {
                during.push((combo, binding));
            }
        }
    }
    (always, during)
}

impl Today {
    fn new(values: ProfileValues, platform: KeyPlatform) -> Self {
        let (always, during) = registrations(&values, platform);
        Self {
            values,
            platform,
            state: CoordinatorState::new(),
            t0: Instant::now(),
            always,
            during,
            held_back: None,
            grace_until: None,
            instruction: false,
            secret: false,
            did: Vec::new(),
        }
    }

    /// The profile in use changes to `values` (the application in front
    /// changed): `shortcut::profile_sync` registers its keys, and the end
    /// takes its values (`profile_sync::choose_at_end`).
    fn switch_to(&mut self, values: ProfileValues) {
        let (always, during) = registrations(&values, self.platform);
        self.values = values;
        self.always = always;
        self.during = during;
    }

    fn at(&self, ms: u64) -> Instant {
        self.t0 + Duration::from_millis(ms)
    }

    fn took(&mut self, effect: Option<Effect>) {
        let Some(effect) = effect else {
            return;
        };
        match effect {
            Effect::Start { .. } => self.did.push(Did::Start),
            Effect::StartSecret { .. } => {
                self.secret = true;
                self.did.push(Did::StartSecret);
            }
            Effect::Reveal { .. } => {
                self.secret = false;
                self.did.push(Did::Reveal);
            }
            Effect::DiscardSecret { .. } => {
                self.secret = false;
                self.did.push(Did::Discard);
            }
            Effect::BeginInstruction { .. } => {
                self.state.on_instruction_result(true);
                self.instruction = true;
                self.did.push(Did::Instruction);
            }
            Effect::Discard { .. } => {
                self.instruction = false;
                self.did.push(Did::Discard);
            }
            Effect::Stop {
                binding_id, end, ..
            } => {
                // A stop of a secret recording shows it first
                // (`coordinator_effects`).
                if std::mem::take(&mut self.secret) {
                    self.did.push(Did::Reveal);
                }
                let asked = self.instruction || end.after_instruction_key();
                let key = resolve(&self.values, &end, &binding_id);
                let steps = crate::workflow::from_lists::end_steps(
                    &self.values,
                    self.platform,
                    &key,
                    self.instruction,
                    asked,
                );
                self.instruction = false;
                self.did.push(Did::End(steps));
                // The dictation is processed before the next one.
                let next = self.state.on_processing_finished();
                self.took(next);
            }
            other => panic!("an effect the comparison doesn't expect: {other:?}"),
        }
    }

    /// The grace windows that ran out by `ms`, and handy-keys' report that
    /// a held-back press is held.
    fn time_until(&mut self, ms: u64) {
        if let Some(back) = self.held_back.as_mut() {
            if !back.held && back.since + HOLD_MS <= ms {
                back.held = true;
                let (id, combo, since) = (back.id.clone(), back.combo, back.since);
                self.tap_through(&id, combo, TapThroughPhase::Held, since + HOLD_MS);
            }
        }
        if self.grace_until.is_some_and(|until| until <= ms) {
            self.grace_until = None;
            while let Some(effect) = self.state.on_grace_expired() {
                self.took(Some(effect));
            }
        }
    }

    fn tap_through(&mut self, id: &str, combo: &str, phase: TapThroughPhase, ms: u64) {
        let at = self.at(ms);
        let roles = if phase == TapThroughPhase::Pressed {
            crate::start_keys::roles_for(&self.values, combo, true)
        } else {
            Roles::default()
        };
        let input = InputEvent {
            binding_id: id.to_string(),
            hotkey_string: combo.to_string(),
            is_pressed: matches!(phase, TapThroughPhase::Pressed | TapThroughPhase::Held),
            hold_threshold: Duration::from_millis(HOLD_MS),
            external: None,
            received_at: at,
            roles,
        };
        let effect = self.state.on_tap_through(input, phase, at);
        if matches!(phase, TapThroughPhase::Released | TapThroughPhase::Tapped) {
            self.grace_until = Some(ms + RELEASE_GRACE.as_millis() as u64);
        }
        self.took(effect);
    }

    /// Handy-keys hands the held-back key to the app: another key went down
    /// before its hold time.
    fn interrupt(&mut self, ms: u64) {
        if let Some(back) = self.held_back.take_if(|back| !back.held) {
            self.tap_through(&back.id, back.combo, TapThroughPhase::Tapped, ms);
        }
    }

    fn recording(&self) -> bool {
        matches!(
            self.state.stage,
            Stage::Recording(_) | Stage::Instruction(_)
        )
    }

    fn binding(&self, combo: &str) -> Option<Binding> {
        let during = self.recording().then_some(&self.during);
        self.always
            .iter()
            .chain(during.into_iter().flatten())
            .find(|(registered, _)| crate::key_sides::identical_press(registered, combo))
            .map(|(_, binding)| binding.clone())
    }

    fn command(&mut self, ms: u64, name: &str) {
        self.time_until(ms);
        let Some((binding_id, end)) =
            crate::start_keys::remote_toggle(&self.values, name == TOGGLE_POST_PROCESS)
        else {
            return;
        };
        let at = self.at(ms);
        let input = InputEvent {
            binding_id,
            hotkey_string: name.to_string(),
            is_pressed: true,
            hold_threshold: Duration::ZERO,
            external: Some(end),
            received_at: at,
            roles: Roles::default(),
        };
        let effect = self.state.on_input(input, at);
        self.took(effect);
    }

    fn key(&mut self, ms: u64, combo: &'static str, pressed: bool) {
        self.time_until(ms);
        if pressed {
            self.interrupt(ms);
        }
        let at = self.at(ms);
        let Some(binding) = self.binding(combo) else {
            return;
        };
        let effect = match &binding {
            Binding::Dictation(id, true) if pressed && !self.state.tap_through_paused() => {
                self.held_back = Some(HeldBack {
                    combo,
                    id: id.clone(),
                    since: ms,
                    held: false,
                });
                self.tap_through(id, combo, TapThroughPhase::Pressed, ms);
                return;
            }
            Binding::Dictation(id, true)
                if !pressed && self.held_back.as_ref().is_some_and(|b| b.combo == combo) =>
            {
                let back = self.held_back.take().unwrap();
                let phase = if back.held {
                    TapThroughPhase::Released
                } else {
                    TapThroughPhase::Tapped
                };
                self.tap_through(id, combo, phase, ms);
                return;
            }
            Binding::Dictation(id, _) => {
                let roles = if pressed {
                    crate::start_keys::roles_for(&self.values, combo, true)
                } else {
                    Roles::default()
                };
                let input = InputEvent {
                    binding_id: id.clone(),
                    hotkey_string: combo.to_string(),
                    is_pressed: pressed,
                    hold_threshold: Duration::from_millis(HOLD_MS),
                    external: None,
                    received_at: at,
                    roles,
                };
                self.state.on_input(input, at)
            }
            Binding::End(id) if pressed => self.state.on_end_key(id),
            Binding::End(_) => None,
            Binding::Instruction(id) => {
                let id = id.clone();
                self.state
                    .on_instruction_key(&id, pressed, at, Duration::from_millis(HOLD_MS))
            }
        };
        if !pressed {
            self.grace_until = Some(ms + RELEASE_GRACE.as_millis() as u64);
        }
        self.took(effect);
    }

    fn run(values: &[ProfileValues], platform: KeyPlatform, keys: &[Key]) -> Vec<Did> {
        let mut today = Self::new(values[0].clone(), platform);
        for key in keys {
            match *key {
                Key::Down(ms, combo) => today.key(ms, combo, true),
                Key::Up(ms, combo) => today.key(ms, combo, false),
                Key::Command(ms, name) => today.command(ms, name),
                Key::Switch(ms, to) => {
                    today.time_until(ms);
                    today.switch_to(values[to].clone());
                }
            }
        }
        today.time_until(u64::MAX / 2);
        today.did
    }
}

/// What the steps of the exits taken did.
fn did_of(taken: Vec<crate::workflow::tests::sequences::Taken>) -> Vec<Did> {
    let mut did = Vec::new();
    for taken in taken {
        let mut ends = false;
        for step in &taken.steps {
            match step.action {
                Action::DiscardRecording => did.push(Did::Discard),
                Action::StartSecret => did.push(Did::StartSecret),
                Action::RevealRecording => did.push(Did::Reveal),
                Action::StartRecording => did.push(Did::Start),
                Action::StartInstruction => did.push(Did::Instruction),
                Action::StopRecording => ends = taken.to == REST,
                _ => {}
            }
        }
        if ends {
            let steps = taken
                .steps
                .into_iter()
                .filter(|step| step.action != Action::RevealRecording)
                .collect();
            did.push(Did::End(steps));
        }
    }
    did
}

/// What the workflows of `values` do with `keys` on `platform`.
fn workflow_did(values: &[ProfileValues], platform: KeyPlatform, keys: &[Key]) -> Vec<Did> {
    let workflows: Vec<_> = values
        .iter()
        .map(|values| {
            crate::workflow::from_lists(
                values,
                HOLD_MS,
                platform,
                KeyboardImplementation::HandyKeys,
            )
            .workflow
        })
        .collect();
    did_of(play(&Player::new(&workflows), keys))
}

use Key::{Command, Down, Switch, Up};

/// The sequences both come to the same with, on Windows and on macOS.
fn alike() -> Vec<(&'static str, Vec<Key>)> {
    let start = "ctrl+space";
    let hold = "ctrl+shift+space";
    vec![
        (
            "tapped twice",
            vec![Down(0, start), Up(100, start), Down(1000, start)],
        ),
        ("held", vec![Down(0, start), Up(800, start)]),
        (
            "a hold key alone, short",
            vec![Down(0, hold), Up(100, hold)],
        ),
        ("a hold key alone, held", vec![Down(0, hold), Up(900, hold)]),
        (
            "a tapped instruction key locks, an end sends",
            vec![
                Down(0, start),
                Up(100, start),
                Down(1000, "tab"),
                Up(1100, "tab"),
                Down(3000, "shift+return"),
            ],
        ),
        (
            "a held instruction key sends with its values",
            vec![
                Down(0, start),
                Up(100, start),
                Down(1000, "tab"),
                Up(1400, "tab"),
            ],
        ),
        (
            "in the instruction a hold key ends as the end of its combination",
            vec![
                Down(0, start),
                Up(100, start),
                Down(1000, "tab"),
                Up(1100, "tab"),
                Down(2000, hold),
                Up(2100, hold),
                Down(3000, start),
            ],
        ),
        (
            "the hold key's release after a tapped instruction key sends",
            vec![
                Down(0, hold),
                Down(500, "ctrl+shift+tab"),
                Up(600, "ctrl+shift+tab"),
                Up(900, hold),
            ],
        ),
        (
            "the hold key's release while the instruction key is down does nothing",
            vec![
                Down(0, hold),
                Down(500, "ctrl+shift+tab"),
                Up(900, hold),
                Up(1500, "ctrl+shift+tab"),
            ],
        ),
        (
            "an instruction key tapped after the hold key's release locks",
            vec![
                Down(0, hold),
                Down(700, "ctrl+shift+tab"),
                Up(800, hold),
                Up(900, "ctrl+shift+tab"),
                Down(3000, "shift+return"),
            ],
        ),
        (
            "after the hold key's release its next press is the end of its combination",
            vec![
                Down(0, hold),
                Down(500, "ctrl+shift+tab"),
                Up(600, hold),
                Up(700, "ctrl+shift+tab"),
                Down(2000, hold),
            ],
        ),
        (
            "a long held start key leaves the end to the instruction key",
            vec![
                Down(0, start),
                Down(1000, "ctrl+tab"),
                Up(1200, start),
                Up(2000, "ctrl+tab"),
            ],
        ),
        (
            "an instruction key tapped after a long held start key locks",
            vec![
                Down(0, start),
                Down(1000, "ctrl+tab"),
                Up(1100, start),
                Up(1200, "ctrl+tab"),
                Down(3000, "shift+return"),
            ],
        ),
        (
            "a hold key alone with a tapped instruction key, short: discarded",
            vec![
                Down(0, hold),
                Down(50, "ctrl+shift+tab"),
                Up(80, "ctrl+shift+tab"),
                Up(100, hold),
            ],
        ),
        (
            "review 1: the held key's release ends only its own combination",
            vec![
                Down(0, start),
                Down(50, "ctrl+tab"),
                Up(200, start),
                Up(600, "ctrl+tab"),
            ],
        ),
        (
            "review 2: the hold time belongs to the press",
            vec![
                Down(0, start),
                Down(1000, "ctrl+tab"),
                Up(1200, start),
                Up(1350, "ctrl+tab"),
            ],
        ),
        (
            "review 3: ⌃⇥ in a free recording",
            vec![
                Down(0, start),
                Up(100, start),
                Down(1000, "ctrl+tab"),
                Up(1100, "ctrl+tab"),
                Down(2000, "shift+return"),
            ],
        ),
        (
            "second review 8: a short hold with a tapped instruction runs on, as today",
            vec![
                Down(0, start),
                Down(50, "ctrl+tab"),
                Up(80, "ctrl+tab"),
                Up(100, start),
                Down(2000, "shift+return"),
            ],
        ),
        (
            "second review 10: a release that comes after the hold time is long",
            vec![Down(0, start), Up(500, start)],
        ),
        (
            "a command starts, the next one ends",
            vec![Command(0, TOGGLE), Command(1000, TOGGLE)],
        ),
        (
            "a command asking for post-processing ends a running recording",
            vec![
                Down(0, start),
                Up(100, start),
                Command(1000, TOGGLE_POST_PROCESS),
            ],
        ),
        (
            "a command ends the instruction",
            vec![
                Down(0, start),
                Up(100, start),
                Down(1000, "tab"),
                Up(1100, "tab"),
                Command(2000, TOGGLE),
            ],
        ),
    ]
}

/// The sequences of macOS's keys that reach the app in front at a short
/// press, both come to the same with.
fn alike_on_macos() -> Vec<(&'static str, Vec<Key>)> {
    vec![
        (
            "a tap goes to the app",
            vec![Down(0, "space"), Up(100, "space")],
        ),
        (
            "a hold shows and sends",
            vec![Down(0, "space"), Up(900, "space")],
        ),
        (
            "another key interrupts",
            vec![
                Down(0, "space"),
                Down(100, "x"),
                Up(150, "x"),
                Up(200, "space"),
            ],
        ),
        (
            "second review 2: another own key starts its own secret recording",
            vec![
                Down(0, "space"),
                Down(80, "return"),
                Up(120, "space"),
                Up(900, "return"),
            ],
        ),
        (
            "second review 2: another own key that is a start key starts",
            vec![
                Down(0, "return"),
                Down(80, "ctrl+space"),
                Up(120, "return"),
                Up(900, "ctrl+space"),
            ],
        ),
        (
            "second review 9: a command in the secret recording shows it and ends",
            vec![Down(0, "space"), Command(100, TOGGLE), Up(200, "space")],
        ),
        (
            "a secret recording held on to the instruction",
            vec![
                Down(0, "space"),
                Down(500, "tab"),
                Up(900, "tab"),
                Up(1000, "space"),
            ],
        ),
    ]
}

#[test]
fn today_s_coordinator_and_the_workflow_come_to_the_same() {
    let mut differ = Vec::new();
    let mut compare = |values: &[ProfileValues], platform, what: &str, keys: &[Key]| {
        let today = Today::run(values, platform, keys);
        assert!(!today.is_empty(), "{what}: nothing happened today");
        let workflow = workflow_did(values, platform, keys);
        if workflow != today {
            differ.push(format!(
                "{platform:?}, {what}:\n  today    {today:?}\n  workflow {workflow:?}"
            ));
        }
    };
    for platform in [KeyPlatform::Windows, KeyPlatform::Macos] {
        for (what, keys) in alike() {
            compare(&[values()], platform, what, &keys);
        }
    }
    for (what, keys) in alike_on_macos() {
        compare(&[mac_values()], KeyPlatform::Macos, what, &keys);
    }
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}

#[test]
fn a_hold_key_that_is_the_instruction_key_ends_as_today() {
    // Second review 14: a hold key with the instruction key's combination
    // (macOS, where its short press reaches the app in front at rest). In a
    // recording its press goes on to the instruction, and a tap of it
    // already sends.
    let mut values = values();
    values.hold_keys.push(entry("hold_tab", "tab", "", true));
    let values = vec![values];
    for keys in [
        vec![
            Down(0, "ctrl+space"),
            Up(100, "ctrl+space"),
            Down(1000, "tab"),
            Up(1100, "tab"),
            Down(3000, "shift+return"),
        ],
        vec![
            Down(0, "ctrl+space"),
            Up(100, "ctrl+space"),
            Down(1000, "tab"),
            Up(1600, "tab"),
        ],
        vec![Down(0, "tab"), Up(100, "tab")],
        vec![Down(0, "tab"), Up(800, "tab")],
    ] {
        let today = Today::run(&values, KeyPlatform::Macos, &keys);
        assert_eq!(
            workflow_did(&values, KeyPlatform::Macos, &keys),
            today,
            "{keys:?}"
        );
    }
}

#[test]
fn an_end_of_the_profile_switched_to_ends_as_today() {
    // Second review 4: a recording started in profile A, the application in
    // front changes to one of profile B, whose end key A doesn't have: it
    // ends with B's values.
    let a = values();
    let mut b = values();
    b.end_keys
        .push(entry("b_end", "ctrl+return", "{Enter}", false));
    b.end_keys[2].append_text = String::new();
    let values = vec![a, b];
    for platform in [KeyPlatform::Windows, KeyPlatform::Macos] {
        for keys in [
            vec![
                Down(0, "ctrl+space"),
                Up(100, "ctrl+space"),
                Switch(500, 1),
                Down(1000, "ctrl+return"),
            ],
            vec![
                Down(0, "ctrl+space"),
                Up(100, "ctrl+space"),
                Switch(500, 1),
                Down(1000, "shift+return"),
            ],
            vec![Down(0, "ctrl+space"), Switch(500, 1), Up(900, "ctrl+space")],
            vec![
                Down(0, "ctrl+space"),
                Up(100, "ctrl+space"),
                Down(1000, "tab"),
                Switch(1100, 1),
                Up(1600, "tab"),
            ],
        ] {
            let today = Today::run(&values, platform, &keys);
            assert!(today.contains(&Did::Start), "{keys:?}");
            assert_eq!(
                workflow_did(&values, platform, &keys),
                today,
                "{platform:?}: {keys:?}"
            );
        }
    }
}

/// xorshift64*: the same numbers on every system and every run.
struct Numbers(u64);

impl Numbers {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// A sequence made at random from `combos`: a combination goes down only
/// while its main key is up, and up only while it is down, every key goes
/// up at the end; now and then a command. The time between two events is
/// at least 60 ms, past today's 30 ms of debouncing and 50 ms of grace
/// after a release, which are outside the workflow.
fn random_keys(numbers: &mut Numbers, combos: &[&'static str], with_commands: bool) -> Vec<Key> {
    const GAPS: [u64; 8] = [60, 90, 150, 240, 300, 360, 700, 1500];
    let main = |combo: &str| combo.rsplit('+').next().unwrap_or(combo).to_string();
    let mut keys = Vec::new();
    let mut down: Vec<&'static str> = Vec::new();
    let mut ms = 0;
    let events = 3 + numbers.below(9);
    for _ in 0..events {
        ms += GAPS[numbers.below(GAPS.len())];
        if with_commands && numbers.below(12) == 0 {
            let name = [TOGGLE, TOGGLE_POST_PROCESS][numbers.below(2)];
            keys.push(Command(ms, name));
            continue;
        }
        if !down.is_empty() && numbers.below(2) == 0 {
            let combo = down.remove(numbers.below(down.len()));
            keys.push(Up(ms, combo));
            continue;
        }
        let combo = combos[numbers.below(combos.len())];
        if down.iter().any(|held| main(held) == main(combo)) {
            continue;
        }
        down.push(combo);
        keys.push(Down(ms, combo));
    }
    while let Some(combo) = down.pop() {
        ms += GAPS[numbers.below(GAPS.len())];
        keys.push(Up(ms, combo));
    }
    keys
}

#[test]
fn today_s_coordinator_and_the_workflow_come_to_the_same_at_random() {
    let windows = [
        "ctrl+space",
        "ctrl+shift+space",
        "tab",
        "ctrl+tab",
        "ctrl+shift+tab",
        "shift+return",
        "x",
    ];
    let macos = [
        "ctrl+space",
        "ctrl+shift+space",
        "tab",
        "ctrl+tab",
        "space",
        "return",
        "shift+return",
        "x",
    ];
    let cases = [
        (KeyPlatform::Windows, vec![values()], &windows[..]),
        (KeyPlatform::Macos, vec![values()], &windows[..]),
        (KeyPlatform::Macos, vec![mac_values()], &macos[..]),
    ];
    let mut numbers = Numbers(0x2178_5eed);
    let mut compared = 0;
    for (platform, values, combos) in cases {
        for _ in 0..1500 {
            let keys = random_keys(&mut numbers, combos, true);
            let today = Today::run(&values, platform, &keys);
            let workflow = workflow_did(&values, platform, &keys);
            assert_eq!(workflow, today, "{platform:?}: {keys:?}");
            compared += 1;
        }
    }
    assert_eq!(compared, 4500);
}
