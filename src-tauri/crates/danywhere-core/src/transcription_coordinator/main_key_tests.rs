//! DanyWhere: a combination ends when its main key goes up, on every
//! system alike (`main_key`, the user, 2026-12-16). Each test plays the
//! person's fingers on a keyboard, lets each system's shortcut backend
//! report what it reports of them, sends the reports through
//! [`MainKeyReleases`] where the shortcut handler does (Tauri's shortcuts),
//! and hands what comes out to the coordinator's state. Each effect is
//! noted with the moment, in milliseconds of the test, that brought it
//! about.
//!
//! handy-keys keeps the rule itself (DanyWhere's fork: its manager ends a
//! combination with its main key's key-up, a tap-through press lets a
//! lifted modifier decide nothing), so its reports are modelled as the
//! library makes them; MacOS's system shortcuts (Carbon) report a release
//! with the first key that goes up, and [`MainKeyReleases`] holds that back.

use super::*;
use crate::key_combo::{Hotkey, Key, Modifiers};
use crate::main_key::{KeyState, MainKeyReleases, Reported};
use std::collections::HashSet;
use std::sync::{mpsc, Arc, Mutex};

/// When a system's shortcut backend reports a combination released.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reports {
    /// Once its modifiers no longer match, or its key goes up, whichever
    /// comes first: the system shortcuts of macOS (Carbon, Tauri's
    /// shortcuts and the Secure Input fallback).
    WhenItStopsMatching,
    /// Only with its main key: handy-keys on every system, Tauri's
    /// shortcuts on Windows (global-hotkey asks for the key's state and
    /// reports the release when the key goes up) and X11's grabs.
    WithItsMainKey,
}

#[derive(Debug, Clone, Copy)]
struct System {
    name: &'static str,
    reports: Reports,
    /// handy-keys: a press on a main key that a pressed combination holds
    /// presses nothing, and a hold shortcut alone is tap-through where
    /// `tap_through` says so.
    library: bool,
    /// macOS with handy-keys: a hold shortcut alone is registered
    /// tap-through (`key_combo::registration`).
    tap_through: bool,
    /// The shortcut handler sends the reports through [`MainKeyReleases`]
    /// (Tauri's shortcuts).
    gate: bool,
    /// Whether the gate can read the keys' state (`KeyState`).
    reads_keys: bool,
}

/// Every system with each of its keyboard libraries.
const SYSTEMS: [System; 6] = [
    System {
        name: "macOS with Accessibility (handy-keys)",
        reports: Reports::WithItsMainKey,
        library: true,
        tap_through: true,
        gate: false,
        reads_keys: false,
    },
    System {
        name: "macOS without Accessibility (Carbon)",
        reports: Reports::WhenItStopsMatching,
        library: false,
        tap_through: false,
        gate: true,
        reads_keys: true,
    },
    System {
        name: "Windows (handy-keys)",
        reports: Reports::WithItsMainKey,
        library: true,
        tap_through: false,
        gate: false,
        reads_keys: false,
    },
    System {
        name: "Windows (Tauri's shortcuts)",
        reports: Reports::WithItsMainKey,
        library: false,
        tap_through: false,
        gate: true,
        reads_keys: true,
    },
    System {
        name: "Linux X11 (Tauri's shortcuts)",
        reports: Reports::WithItsMainKey,
        library: false,
        tap_through: false,
        gate: true,
        reads_keys: true,
    },
    System {
        name: "Linux (handy-keys)",
        reports: Reports::WithItsMainKey,
        library: true,
        tap_through: false,
        gate: false,
        reads_keys: false,
    },
];

/// A key the fingers move: Control or Shift (left), or a main key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Finger {
    Ctrl,
    Shift,
    Main(Key),
}

/// The keyboard as the system holds it.
#[derive(Default)]
struct Board {
    keys: Mutex<HashSet<Key>>,
}

impl KeyState for Board {
    fn down(&self, key: Key) -> Option<bool> {
        Some(self.keys.lock().unwrap().contains(&key))
    }
}

/// A shortcut registered on the backend.
struct Bound {
    binding: &'static str,
    name: &'static str,
    combination: Hotkey,
    roles: Roles,
}

/// The combination of the hold shortcut in a test.
const HOLD_RETURN: &str = "ctrl+return";
const HOLD_SPACE: &str = "ctrl+space";
/// The instruction shortcut ⇥, and as it is registered while a hold
/// shortcut's ⌃ is down (`instruction_keys::bindings_while_holding_on`).
const TAB_ALONE: &str = "instruction_key:tab";
const TAB_HELD: &str = "instruction_key:tab#held:ctrl";

fn bound(binding: &'static str, name: &'static str, roles: Roles) -> Bound {
    Bound {
        binding,
        name,
        combination: name.parse().unwrap(),
        roles,
    }
}

/// ⌃↩ as a start and hold shortcut, tapped it locks, held it ends.
fn start_and_hold_on_return() -> Vec<Bound> {
    vec![bound(
        HOLD,
        HOLD_RETURN,
        roles(Some("start"), Some("hold_post"), None),
    )]
}

/// ⌃ Space held to talk.
fn hold_on_space() -> Vec<Bound> {
    vec![bound(HOLD, HOLD_SPACE, only_hold())]
}

/// ⌃↩ held to talk, with the instruction shortcut ⇥.
fn hold_on_return_with_tab() -> Vec<Bound> {
    vec![
        bound(HOLD, HOLD_RETURN, only_hold()),
        bound(TAB_ALONE, "tab", Roles::default()),
        bound(TAB_HELD, "ctrl+tab", Roles::default()),
    ]
}

/// A tap-through press held back by the library, as its `TapThrough`
/// holds it: decided at its hold time, by its key's key-up, or by another
/// key or a modifier of another combination.
struct HeldBack {
    binding: &'static str,
    deadline: Instant,
}

/// One run: the fingers, the backend, the gate and the coordinator.
struct Run {
    system: System,
    /// The tap-through press held back, if any.
    held_back: Option<HeldBack>,
    /// Tap-through presses decided as holds, until their key goes up.
    tap_held: HashSet<&'static str>,
    /// Releases reported together go in this order or the other.
    reversed: bool,
    board: Arc<Board>,
    modifiers: Modifiers,
    bound: Vec<Bound>,
    pressed: HashSet<&'static str>,
    gate: MainKeyReleases,
    released: mpsc::Receiver<(&'static str, Instant)>,
    tell: mpsc::Sender<(&'static str, Instant)>,
    state: CoordinatorState,
    effects: Vec<(u64, Effect)>,
    t0: Instant,
}

impl Run {
    fn new(system: System, reversed: bool, bound: Vec<Bound>) -> Self {
        let board = Arc::new(Board::default());
        let keys: Option<Arc<dyn KeyState>> = system.reads_keys.then(|| {
            let keys: Arc<dyn KeyState> = board.clone();
            keys
        });
        let (tell, released) = mpsc::channel();
        Self {
            system,
            held_back: None,
            tap_held: HashSet::new(),
            reversed,
            board,
            modifiers: Modifiers::empty(),
            bound,
            pressed: HashSet::new(),
            gate: MainKeyReleases::by_hand(keys).reported(match system.reports {
                Reports::WhenItStopsMatching => Reported::WithItsFirstKey,
                Reports::WithItsMainKey => Reported::WithItsMainKey,
            }),
            released,
            tell,
            state: CoordinatorState::new(),
            effects: Vec::new(),
            t0: Instant::now(),
        }
    }

    fn down(&mut self, finger: Finger, at_ms: u64) {
        let at = self.t0 + ms(at_ms);
        self.settle(at);
        match finger {
            Finger::Ctrl => {
                self.modifiers |= Modifiers::CTRL_LEFT;
                // Ctrl is the held-back combination's own modifier:
                // pressed again, it decides nothing.
            }
            Finger::Shift => self.modifiers |= Modifiers::SHIFT_LEFT,
            Finger::Main(key) => {
                self.board.keys.lock().unwrap().insert(key);
                // Another key down while a press is held back: the press
                // goes out first, as a tap.
                self.tap_other_key(key, at);
                self.match_presses(key, at);
            }
        }
        self.settle(at);
    }

    /// The main key's auto-repeat: a backend may match it again where its
    /// combination isn't pressed.
    fn repeat(&mut self, key: Key, at_ms: u64) {
        let at = self.t0 + ms(at_ms);
        self.settle(at);
        self.match_presses(key, at);
        self.settle(at);
    }

    fn up(&mut self, finger: Finger, at_ms: u64) {
        let at = self.t0 + ms(at_ms);
        self.settle(at);
        let mut ending: Vec<usize> = Vec::new();
        match finger {
            Finger::Ctrl | Finger::Shift => {
                // A lifted modifier decides nothing about a held-back
                // tap-through press.
                self.modifiers.remove(if finger == Finger::Ctrl {
                    Modifiers::CTRL_LEFT
                } else {
                    Modifiers::SHIFT_LEFT
                });
                if self.system.reports == Reports::WhenItStopsMatching {
                    for (index, bound) in self.bound.iter().enumerate() {
                        if self.pressed.contains(bound.binding)
                            && !bound.combination.modifiers.matches(self.modifiers)
                        {
                            ending.push(index);
                        }
                    }
                }
            }
            Finger::Main(key) => {
                self.board.keys.lock().unwrap().remove(&key);
                self.tap_key_up(key, at);
                for (index, bound) in self.bound.iter().enumerate() {
                    if self.pressed.contains(bound.binding) && bound.combination.key == Some(key) {
                        ending.push(index);
                    }
                }
            }
        }
        if self.reversed {
            ending.reverse();
        }
        for index in ending {
            let (binding, name) = (self.bound[index].binding, self.bound[index].name);
            self.pressed.remove(binding);
            if !self.system.gate {
                self.deliver(binding, false, at);
                continue;
            }
            let tell = self.tell.clone();
            self.gate.released(
                name,
                at,
                Box::new(move |at| {
                    let _ = tell.send((binding, at));
                }),
            );
        }
        self.settle(at);
    }

    /// Whether `bound` is a hold shortcut alone that the library registers
    /// tap-through here.
    fn is_tap_through(&self, bound: &Bound) -> bool {
        self.system.tap_through && bound.roles.start.is_none() && bound.roles.hold.is_some()
    }

    fn match_presses(&mut self, key: Key, at: Instant) {
        // handy-keys: a press on a main key a pressed combination holds is
        // its autorepeat, and presses nothing.
        let held_by_a_pressed_one = self.bound.iter().any(|bound| {
            bound.combination.key == Some(key)
                && (self.pressed.contains(bound.binding) || self.tap_held.contains(bound.binding))
        }) || self
            .held_back
            .as_ref()
            .is_some_and(|h| self.bound_named(h.binding).combination.key == Some(key));
        if self.system.library && held_by_a_pressed_one {
            return;
        }
        let matching: Vec<usize> = self
            .bound
            .iter()
            .enumerate()
            .filter(|(_, bound)| {
                bound.combination.key == Some(key)
                    && bound.combination.modifiers.matches(self.modifiers)
                    && !self.pressed.contains(bound.binding)
                    && !self.tap_held.contains(bound.binding)
            })
            .map(|(index, _)| index)
            .collect();
        for index in matching {
            let (binding, name) = (self.bound[index].binding, self.bound[index].name);
            if self.is_tap_through(&self.bound[index]) {
                self.held_back = Some(HeldBack {
                    binding,
                    deadline: at + THRESHOLD,
                });
                self.report_tap(binding, TapThroughPhase::Pressed, at);
                continue;
            }
            self.pressed.insert(binding);
            let tell = self.tell.clone();
            let release: crate::main_key::Release = Box::new(move |at| {
                let _ = tell.send((binding, at));
            });
            if !self.system.gate || self.gate.pressed(name, at, release) {
                self.drain();
                self.deliver(binding, true, at);
            }
        }
    }

    fn bound_named(&self, binding: &str) -> &Bound {
        self.bound.iter().find(|b| b.binding == binding).unwrap()
    }

    /// Another key goes down: a held-back press goes out first, as a tap.
    fn tap_other_key(&mut self, key: Key, at: Instant) {
        let Some(held) = self.held_back.as_ref() else {
            return;
        };
        if self.bound_named(held.binding).combination.key == Some(key) {
            return;
        }
        let binding = held.binding;
        self.held_back = None;
        self.report_tap(binding, TapThroughPhase::Tapped, at);
    }

    /// A key goes up: a held-back press on it is a tap before its hold
    /// time, a hold after it; a press decided as a hold ends.
    fn tap_key_up(&mut self, key: Key, at: Instant) {
        if let Some(held) = self.held_back.as_ref() {
            if self.bound_named(held.binding).combination.key == Some(key) {
                let binding = held.binding;
                let reached = at >= held.deadline;
                self.held_back = None;
                if reached {
                    self.report_tap(binding, TapThroughPhase::Held, at);
                    self.report_tap(binding, TapThroughPhase::Released, at);
                } else {
                    self.report_tap(binding, TapThroughPhase::Tapped, at);
                }
                return;
            }
        }
        let ends: Vec<&'static str> = self
            .tap_held
            .iter()
            .copied()
            .filter(|binding| self.bound_named(binding).combination.key == Some(key))
            .collect();
        for binding in ends {
            self.tap_held.remove(binding);
            self.report_tap(binding, TapThroughPhase::Released, at);
        }
    }

    fn report_tap(&mut self, binding: &'static str, phase: TapThroughPhase, at: Instant) {
        if phase == TapThroughPhase::Held {
            self.tap_held.insert(binding);
        }
        let input = InputEvent {
            binding_id: binding.to_string(),
            hotkey_string: self.bound_named(binding).name.to_string(),
            is_pressed: phase == TapThroughPhase::Pressed,
            hold_threshold: Duration::ZERO,
            external: None,
            received_at: at,
            roles: if phase == TapThroughPhase::Pressed {
                self.bound_named(binding).roles.clone()
            } else {
                Roles::default()
            },
        };
        if let Some(effect) = self.state.on_tap_through(input, phase, at) {
            self.effects.push((self.ms_of(at), self.stamped(effect)));
        }
    }

    /// What the gate's thread and the library's deadline watcher would do
    /// by now, then what the coordinator's thread does once a release's
    /// grace is over.
    fn settle(&mut self, at: Instant) {
        if let Some(held) = self.held_back.as_ref() {
            if held.deadline <= at {
                let (binding, deadline) = (held.binding, held.deadline);
                self.held_back = None;
                self.report_tap(binding, TapThroughPhase::Held, deadline);
            }
        }
        self.gate.look(at);
        self.drain();
        for _ in 0..3 {
            if let Some(effect) = self.state.on_grace_expired() {
                self.effects.push((self.ms_of(at), self.stamped(effect)));
            }
        }
    }

    fn drain(&mut self) {
        let released: Vec<_> = self.released.try_iter().collect();
        for (binding, at) in released {
            self.deliver(binding, false, at);
        }
    }

    fn deliver(&mut self, binding: &'static str, is_pressed: bool, at: Instant) {
        let effect = match crate::instruction_keys::instruction_id_of(binding) {
            Some(id) => self
                .state
                .on_instruction_key(id, binding, is_pressed, at, THRESHOLD),
            None => {
                let bound = self.bound.iter().find(|b| b.binding == binding).unwrap();
                let input = InputEvent {
                    binding_id: binding.to_string(),
                    hotkey_string: bound.name.to_string(),
                    is_pressed,
                    hold_threshold: THRESHOLD,
                    external: None,
                    received_at: at,
                    roles: if is_pressed {
                        bound.roles.clone()
                    } else {
                        Roles::default()
                    },
                };
                self.state.on_input(input, at)
            }
        };
        if let Some(effect) = effect {
            if matches!(effect, Effect::BeginInstruction { .. }) {
                self.state.on_instruction_result(true);
            }
            self.effects.push((self.ms_of(at), self.stamped(effect)));
        }
    }

    /// `effect` with the moment of an instruction key's press counted
    /// from [`epoch`] instead of this run's start, so that an expected
    /// effect can name it.
    fn stamped(&self, effect: Effect) -> Effect {
        match effect {
            Effect::BeginInstruction {
                binding_id,
                instruction_id,
                pressed_at,
            } => Effect::BeginInstruction {
                binding_id,
                instruction_id,
                pressed_at: epoch() + pressed_at.duration_since(self.t0),
            },
            other => other,
        }
    }

    fn ms_of(&self, at: Instant) -> u64 {
        u64::try_from(at.duration_since(self.t0).as_millis()).unwrap()
    }
}

/// The run of `fingers` (each down or up at its time) on `system`.
fn play(
    system: System,
    reversed: bool,
    bound: Vec<Bound>,
    fingers: &[(Finger, bool, u64)],
) -> Vec<(u64, Effect)> {
    let mut run = Run::new(system, reversed, bound);
    for &(finger, down, at) in fingers {
        if down {
            run.down(finger, at);
        } else {
            run.up(finger, at);
        }
    }
    run.effects
}

fn each_system(mut check: impl FnMut(System, bool)) {
    for system in SYSTEMS {
        for reversed in [false, true] {
            check(system, reversed);
        }
    }
}

/// The recording started at 10 ms, when the main key went down: a hold
/// shortcut alone that the library holds back starts it secretly and shows
/// it at its hold time.
fn begun(system: System, binding_roles: &Roles, hotkey: &str) -> Vec<(u64, Effect)> {
    let tap_through =
        system.tap_through && binding_roles.start.is_none() && binding_roles.hold.is_some();
    if tap_through {
        vec![
            (
                10,
                Effect::StartSecret {
                    binding_id: HOLD.to_string(),
                    hotkey_string: hotkey.to_string(),
                },
            ),
            (
                310,
                Effect::Reveal {
                    binding_id: HOLD.to_string(),
                },
            ),
        ]
    } else {
        vec![(
            10,
            Effect::Start {
                binding_id: HOLD.to_string(),
                hotkey_string: hotkey.to_string(),
            },
        )]
    }
}

fn stop_of(at: u64, hotkey: &str, end: EndChoice) -> (u64, Effect) {
    (
        at,
        Effect::Stop {
            binding_id: HOLD.to_string(),
            hotkey_string: hotkey.to_string(),
            kept: crate::workflow::orders::KeptKeys::default(),
            end,
            exit: None,
        },
    )
}

/// A hold too short, ended at `at`: a secret recording goes without a
/// trace.
fn discarded(system: System, at: u64) -> Vec<(u64, Effect)> {
    let binding_id = HOLD.to_string();
    if system.tap_through {
        vec![
            (
                10,
                Effect::StartSecret {
                    binding_id: binding_id.clone(),
                    hotkey_string: HOLD_SPACE.to_string(),
                },
            ),
            (at, Effect::DiscardSecret { binding_id }),
        ]
    } else {
        vec![
            (
                10,
                Effect::Start {
                    binding_id: binding_id.clone(),
                    hotkey_string: HOLD_SPACE.to_string(),
                },
            ),
            (at, Effect::Discard { binding_id }),
        ]
    }
}

/// The moment every run's instruction key press is counted from
/// ([`Run::stamped`]).
fn epoch() -> Instant {
    static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *EPOCH.get_or_init(Instant::now)
}

/// ⇥ went down at 500 ms: the instruction.
fn instruction_begun() -> (u64, Effect) {
    (
        500,
        Effect::BeginInstruction {
            binding_id: HOLD.to_string(),
            instruction_id: "tab".to_string(),
            pressed_at: epoch() + ms(500),
        },
    )
}

fn with(
    mut effects: Vec<(u64, Effect)>,
    more: impl IntoIterator<Item = (u64, Effect)>,
) -> Vec<(u64, Effect)> {
    effects.extend(more);
    effects
}

const CTRL: Finger = Finger::Ctrl;
const SHIFT: Finger = Finger::Shift;
const RETURN: Finger = Finger::Main(Key::Return);
const SPACE: Finger = Finger::Main(Key::Space);
const TAB: Finger = Finger::Main(Key::Tab);

#[test]
fn ctrl_return_ends_alike_whichever_key_goes_up_first() {
    // ↩ goes up at 400 ms, past the threshold: a hold, which ends with
    // its hold end. ⌃ goes up before it (at 200 ms, before the threshold)
    // or after it.
    each_system(|system, reversed| {
        let ctrl_first = play(
            system,
            reversed,
            start_and_hold_on_return(),
            &[
                (CTRL, true, 0),
                (RETURN, true, 10),
                (CTRL, false, 200),
                (RETURN, false, 400),
            ],
        );
        let return_first = play(
            system,
            reversed,
            start_and_hold_on_return(),
            &[
                (CTRL, true, 0),
                (RETURN, true, 10),
                (RETURN, false, 400),
                (CTRL, false, 600),
            ],
        );
        let roles = roles(Some("start"), Some("hold_post"), None);
        let expected = with(
            begun(system, &roles, HOLD_RETURN),
            [stop_of(400, HOLD_RETURN, held("hold_post"))],
        );
        assert_eq!(ctrl_first, expected, "{} (⌃ first)", system.name);
        assert_eq!(return_first, expected, "{} (↩ first)", system.name);
    });
}

#[test]
fn ctrl_space_held_to_talk_ends_alike_whichever_key_goes_up_first() {
    // ⌃ goes up at 200 ms, before the hold time, or after Space.
    each_system(|system, reversed| {
        let ctrl_first = play(
            system,
            reversed,
            hold_on_space(),
            &[
                (CTRL, true, 0),
                (SPACE, true, 10),
                (CTRL, false, 200),
                (SPACE, false, 400),
            ],
        );
        let space_first = play(
            system,
            reversed,
            hold_on_space(),
            &[
                (CTRL, true, 0),
                (SPACE, true, 10),
                (SPACE, false, 400),
                (CTRL, false, 600),
            ],
        );
        let expected = with(
            begun(system, &only_hold(), HOLD_SPACE),
            [stop_of(400, HOLD_SPACE, held("hold_post"))],
        );
        assert_eq!(ctrl_first, expected, "{} (⌃ first)", system.name);
        assert_eq!(space_first, expected, "{} (Space first)", system.name);
    });
}

#[test]
fn space_pressed_before_ctrl_ends_with_space_too() {
    // Space down at 10 ms, ⌃ at 20 ms: Space's repeat at 60 ms matches
    // ⌃ Space. Whichever goes up first, Space ends it.
    each_system(|system, reversed| {
        for ctrl_up in [300, 500] {
            let mut run = Run::new(system, reversed, hold_on_space());
            run.down(SPACE, 10);
            run.down(CTRL, 20);
            run.repeat(Key::Space, 60);
            let mut fingers = [(SPACE, 400), (CTRL, ctrl_up)];
            fingers.sort_by_key(|&(_, at)| at);
            for (finger, at) in fingers {
                run.up(finger, at);
            }
            let ends: Vec<&(u64, Effect)> = run
                .effects
                .iter()
                .filter(|(_, effect)| {
                    matches!(
                        effect,
                        Effect::Stop { .. } | Effect::Discard { .. } | Effect::DiscardSecret { .. }
                    )
                })
                .collect();
            assert_eq!(
                ends,
                vec![&stop_of(400, HOLD_SPACE, held("hold_post"))],
                "{}, ⌃ up at {ctrl_up} ms: {:?}",
                system.name,
                run.effects
            );
        }
    });
}

#[test]
fn the_time_held_counts_to_the_main_keys_release() {
    // ⌃ up long before Space: whether the hold was too short is decided
    // by Space alone.
    each_system(|system, reversed| {
        let short = play(
            system,
            reversed,
            hold_on_space(),
            &[
                (CTRL, true, 0),
                (SPACE, true, 10),
                (CTRL, false, 50),
                (SPACE, false, 200),
            ],
        );
        assert_eq!(short, discarded(system, 200), "{}", system.name);
        let long = play(
            system,
            reversed,
            hold_on_space(),
            &[
                (CTRL, true, 0),
                (SPACE, true, 10),
                (CTRL, false, 50),
                (SPACE, false, 350),
            ],
        );
        assert_eq!(
            long,
            with(
                begun(system, &only_hold(), HOLD_SPACE),
                [stop_of(350, HOLD_SPACE, held("hold_post"))]
            ),
            "{}",
            system.name
        );
    });
}

#[test]
fn ctrl_return_and_tab_held_together_end_by_the_order_of_their_main_keys() {
    // ⌃↩ held to talk, ⇥ pressed at 500 ms: the instruction. The main
    // keys go up at 900 and 1100 ms in either order; ⌃ goes up before
    // both, between them or after both. Every one of the six orders sends
    // with ⇥'s instruction held (its release 400 or 600 ms after its
    // press) when ⇥ goes up, ↩ up before it changing nothing.
    each_system(|system, reversed| {
        for (first, second) in [(RETURN, TAB), (TAB, RETURN)] {
            let runs: Vec<Vec<(u64, Effect)>> = [700, 1000, 1200]
                .into_iter()
                .map(|ctrl_up| {
                    let mut fingers = vec![
                        (CTRL, true, 0),
                        (RETURN, true, 10),
                        (TAB, true, 500),
                        (first, false, 900),
                        (second, false, 1100),
                        (CTRL, false, ctrl_up),
                    ];
                    fingers.sort_by_key(|&(_, _, at)| at);
                    play(system, reversed, hold_on_return_with_tab(), &fingers)
                })
                .collect();
            let tab_up = if first == TAB { 900 } else { 1100 };
            let expected = with(
                begun(system, &only_hold(), HOLD_RETURN),
                [
                    instruction_begun(),
                    // The instruction's release names no combination.
                    stop_of(
                        tab_up,
                        "instruction-key",
                        EndChoice::Instruction("tab".to_string()),
                    ),
                ],
            );
            for (run, ctrl_up) in runs.iter().zip(["before", "between", "after"]) {
                assert_eq!(
                    *run, expected,
                    "{}, {first:?} then {second:?}, ⌃ up {ctrl_up} them",
                    system.name
                );
            }
        }
    });
}

#[test]
fn ctrl_return_and_tab_tapped_together_end_with_return_in_every_order() {
    // ⇥ up 100 ms after its press, before the threshold: tapped, the
    // instruction locks, whenever ⌃ goes up; the recording ends when ↩,
    // which holds it, goes up (`instruction_tests`).
    each_system(|system, reversed| {
        for ctrl_up in [550, 650, 1000] {
            let mut fingers = vec![
                (CTRL, true, 0),
                (RETURN, true, 10),
                (TAB, true, 500),
                (TAB, false, 600),
                (RETURN, false, 900),
                (CTRL, false, ctrl_up),
            ];
            fingers.sort_by_key(|&(_, _, at)| at);
            let effects = play(system, reversed, hold_on_return_with_tab(), &fingers);
            assert_eq!(
                effects,
                with(
                    begun(system, &only_hold(), HOLD_RETURN),
                    [
                        instruction_begun(),
                        stop_of(900, HOLD_RETURN, held("hold_post")),
                    ]
                ),
                "{}, ⌃ up at {ctrl_up} ms",
                system.name
            );
        }
    });
}

#[test]
fn lifting_ctrl_and_pressing_it_again_while_the_main_key_stays_down_ends_nothing() {
    // Once before the hold time (at 100 and 200 ms) and once after it.
    each_system(|system, reversed| {
        let mut run = Run::new(system, reversed, hold_on_space());
        run.down(CTRL, 0);
        run.down(SPACE, 10);
        run.up(CTRL, 100);
        run.down(CTRL, 200);
        run.repeat(Key::Space, 250);
        run.up(CTRL, 500);
        run.down(CTRL, 700);
        run.repeat(Key::Space, 750);
        run.repeat(Key::Space, 800);
        let begun = begun(system, &only_hold(), HOLD_SPACE);
        assert_eq!(run.effects, begun, "{}: Space is still down", system.name);
        run.up(SPACE, 1000);
        run.up(CTRL, 1100);
        assert_eq!(
            run.effects,
            with(begun, [stop_of(1000, HOLD_SPACE, held("hold_post"))]),
            "{}",
            system.name
        );
    });
}

#[test]
fn where_the_keys_cant_be_read_a_lifted_modifier_ends_as_before() {
    // macOS's system shortcuts report the release with the modifier; where
    // the key's state can't be read, today's behaviour stays: ⌃ up at
    // 200 ms, before the threshold, ends a hold too short.
    let system = System {
        name: "Carbon without the keys' state",
        reads_keys: false,
        ..SYSTEMS[1]
    };
    let effects = play(
        system,
        false,
        hold_on_space(),
        &[
            (CTRL, true, 0),
            (SPACE, true, 10),
            (CTRL, false, 200),
            (SPACE, false, 400),
        ],
    );
    assert_eq!(effects, discarded(system, 200));
}

#[test]
fn a_second_combination_on_the_held_main_key_ends_nothing() {
    // ⌃⇧ Space held to talk and ⌃ Space another shortcut (a start, hold or
    // end shortcut); ⇧ lifted first: Space's repeat matches ⌃ Space (X11's
    // grabs and macOS's system shortcuts report it pressed, handy-keys
    // doesn't), which must neither end the recording nor start one.
    // Space's key-up ends it.
    const HOLD_SHIFT_SPACE: &str = "ctrl+shift+space";
    each_system(|system, reversed| {
        for second in [
            roles(Some("start"), None, None),
            roles(Some("start"), Some("hold_direct"), None),
            roles(None, Some("hold_direct"), None),
            roles(None, None, Some("enter")),
        ] {
            let mut run = Run::new(
                system,
                reversed,
                vec![
                    bound(HOLD, HOLD_SHIFT_SPACE, only_hold()),
                    bound(START, HOLD_SPACE, second.clone()),
                ],
            );
            run.down(CTRL, 0);
            run.down(SHIFT, 5);
            run.down(SPACE, 10);
            run.up(SHIFT, 400);
            run.repeat(Key::Space, 450);
            run.repeat(Key::Space, 480);
            run.up(SPACE, 600);
            run.up(CTRL, 700);
            let expected = with(
                begun(system, &only_hold(), HOLD_SHIFT_SPACE),
                [stop_of(600, HOLD_SHIFT_SPACE, held("hold_post"))],
            );
            assert_eq!(run.effects, expected, "{} {second:?}", system.name);
        }
    });
}
