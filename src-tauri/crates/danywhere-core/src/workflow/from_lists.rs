//! The workflow today's lists of keys make: the start, hold, end and
//! instruction shortcuts, the post-processing mode and the hold time, on
//! one system with one keyboard library.
//!
//! It follows every way through the keys as they are registered there
//! (`start_keys::bindings_to_register`, `key_combo::registration`, the
//! ends and instruction keys of `shortcut::profile_sync` during a
//! recording) and what each press, release and passing of the hold time
//! does then (`start_keys::Roles`), and merges equal circles at the end:
//!
//! - at rest a start shortcut alone starts a recording that runs on; a hold
//!   shortcut alone starts one that a release within the hold time
//!   discards, secretly where its short press reaches the app in front
//!   (tap-through: the release, or a press of any other key, discards it
//!   and hands the keys on; another of rest's keys then does what it does
//!   at rest, [`OWN_KEY_IN_SECRET_DOES_ITS_OWN`]; a command shows it and
//!   ends it), visibly elsewhere; both on one combination start one that a
//!   short press leaves running and a long one ends at the release, with
//!   the hold shortcut's values;
//! - during a recording an end shortcut's press ends it with its values,
//!   an instruction shortcut's goes on to the spoken instruction, and any
//!   other registered key does nothing; where two have one combination,
//!   the one registered first has it (an end before an instruction key),
//!   and a start or hold shortcut's press is its instruction before its end
//!   (`start_keys::roles_for`). An instruction key is one key, however many
//!   modifiers of a held key are down with it: which combinations the
//!   system registers for it is [`super::registration`]'s;
//! - a key can go down while others are down unless its main key is down
//!   already: a held key's modifiers may go up meanwhile (519 a);
//! - in the instruction a held key's release ends with its values, the
//!   instruction key's own values where the instruction key was held past
//!   the hold time, counted from its press; while the instruction key is
//!   down the release of the key that holds the recording ends nothing,
//!   only its own combination (519 a), and the instruction key decides; a
//!   start and hold shortcut released within its hold time leaves the
//!   instruction running, as today ([`SHORT_HOLD_WITH_INSTRUCTION_SENDS`]);
//! - commands from outside start a recording at rest and end every one
//!   as `start_keys::remote_toggle` says.
//!
//! A key this system doesn't register stays in the workflow (a profile
//! goes from one computer to another); the checks say so. Lists that hold
//! a combination twice, or one that doesn't read, make a workflow all the
//! same, as today's registration does: the one registered first keeps the
//! combination, the other is left out, and [`Made::left_out`] says why.

use std::collections::{HashMap, VecDeque};
use std::fmt;

use super::keys::can_press;
use super::model::{
    Action, Exit, On, PiecesOverride, RuleOverride, Step, Workflow, OTHER_KEY, REST, TOGGLE,
    TOGGLE_POST_PROCESS,
};
use crate::append_text::KeyPlatform;
use crate::end_keys::{EndChoice, EndKey};
use crate::key_combo::registration::key_registration;
use crate::key_combo::registration::KeyRegistration;
use crate::key_sides::{identical_press, same_press};
use crate::profiles::ProfileValues;
use crate::settings::{AppSettings, KeyboardImplementation};
use crate::start_keys::Roles;

/// Whether a press of another of rest's keys during a secret recording
/// does what it does at rest, after the secret recording was discarded and
/// the held key handed on, as today: handy-keys reports the held key as
/// tapped, and the other key's press comes as its own (second review of
/// 2026-12-17, 2; our reading, not the user's word). With `false`, such a
/// press is any other key's: both keys go to the app in front.
pub const OWN_KEY_IN_SECRET_DOES_ITS_OWN: bool = true;

/// Whether a start and hold shortcut released within its hold time, after
/// it went on to the instruction, sends as the approved drawing of the
/// workflow has it; with `false` the instruction runs on, as today
/// (second review of 2026-12-17, 8; our reading, not the user's word).
pub const SHORT_HOLD_WITH_INSTRUCTION_SENDS: bool = false;

/// Why an entry of the lists is left out of the workflow, in the form of
/// the lists' own checks (`end-key-shortcut-twice:<combination>`, …).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListProblem {
    pub reason: String,
}

impl fmt::Display for ListProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.reason)
    }
}

/// The workflow lists make, and what of them it leaves out.
#[derive(Debug, Clone)]
pub struct Made {
    pub workflow: Workflow,
    /// The entries left out, each with its reason, in the lists' order.
    pub left_out: Vec<ListProblem>,
}

/// The workflows of the defaults and of each profile.
#[derive(Debug, Clone)]
pub struct LayerWorkflows {
    pub defaults: Made,
    /// Each profile's, by its id, in the settings' order.
    pub profiles: Vec<(String, Made)>,
}

/// [`from_lists`] for the defaults and each profile of `settings` on
/// `platform`, with the settings' keyboard library and hold time.
pub fn for_settings(settings: &AppSettings, platform: KeyPlatform) -> LayerWorkflows {
    let make = |values: &ProfileValues| {
        from_lists(
            values,
            settings.hold_threshold_ms,
            platform,
            settings.keyboard_implementation,
        )
    };
    let defaults = settings
        .default_values
        .clone()
        .unwrap_or_else(|| ProfileValues::from_settings(settings));
    LayerWorkflows {
        defaults: make(&defaults),
        profiles: settings
            .profiles
            .iter()
            .map(|profile| (profile.id.clone(), make(&profile.values)))
            .collect(),
    }
}

/// The workflow `values`' lists make with hold time `hold_ms` on
/// `platform` with keyboard library `library`, its equal circles merged.
pub fn from_lists(
    values: &ProfileValues,
    hold_ms: u64,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Made {
    let (values, left_out) = usable(values);
    let lists = Lists::new(&values, platform, library);
    Made {
        workflow: lists.workflow(hold_ms).merged(),
        left_out,
    }
}

/// `values` with only the entries today's registration takes: an entry
/// without a combination registers nothing (`start_keys::bindings_to_register`);
/// one that doesn't read can't be registered; of two with one combination
/// in a list, or with combinations one press fires together
/// (`key_sides::same_press`, not the very same combination) in two lists,
/// the first registered keeps it: the start shortcuts, the hold shortcuts,
/// the ends, the instruction keys. The very same combination in two lists
/// is no problem: one press, several roles (`start_keys::roles_for`).
fn usable(values: &ProfileValues) -> (ProfileValues, Vec<ListProblem>) {
    let mut values = values.clone();
    let mut left_out = Vec::new();
    let mut kept: Vec<(&'static str, String)> = Vec::new();
    let mut keep = |list: &'static str, shortcut: &str| -> bool {
        let shortcut = shortcut.trim();
        if shortcut.is_empty() {
            return false;
        }
        if !super::keys::readable(shortcut) {
            left_out.push(ListProblem {
                reason: format!("{list}-key-unreadable:{shortcut}"),
            });
            return false;
        }
        for (other_list, other) in &kept {
            if !same_press(other, shortcut) {
                continue;
            }
            let reason = if *other_list == list {
                format!("{list}-key-shortcut-twice:{shortcut}")
            } else if identical_press(other, shortcut) {
                continue;
            } else {
                format!("keys-overlap:{other}:{shortcut}")
            };
            left_out.push(ListProblem { reason });
            return false;
        }
        kept.push((list, shortcut.to_string()));
        true
    };
    values.start_keys.retain(|key| keep("start", &key.shortcut));
    values.hold_keys.retain(|key| keep("hold", &key.shortcut));
    values.end_keys.retain(|key| keep("end", &key.shortcut));
    values
        .instruction_keys
        .retain(|key| keep("instruction", &key.shortcut));
    (values, left_out)
}

/// A start or hold shortcut that is down, with its hold time.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Down {
    combo: String,
    /// The hold shortcut whose values its release ends with.
    hold_id: String,
    /// While its hold time runs: what a release within it does.
    timer: Option<Short>,
}

impl Down {
    fn long(&self) -> Self {
        Self {
            timer: None,
            ..self.clone()
        }
    }

    /// The key as it holds the instruction's recording: a hold shortcut
    /// alone still discards everything at a short release, as today; a
    /// start and hold shortcut's short release leaves the instruction
    /// running, as today, or sends, as the approved drawing has it
    /// ([`SHORT_HOLD_WITH_INSTRUCTION_SENDS`]).
    fn in_instruction(&self) -> Self {
        match self.timer {
            Some(Short::Locks) if SHORT_HOLD_WITH_INSTRUCTION_SENDS => self.long(),
            _ => self.clone(),
        }
    }
}

/// What a release within the hold time does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Short {
    /// The recording runs on (start and hold shortcut on one combination).
    Locks,
    /// The recording goes (a hold shortcut alone).
    Discards,
}

/// An instruction key that is down, by its own combination, whatever
/// modifiers of a held key were down with it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct InstructionDown {
    combo: String,
    id: String,
    /// Its hold time runs.
    timer: bool,
}

/// Where the lists are, as the circles of the workflow before merging.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum State {
    Rest,
    /// A tap-through hold shortcut is down, only the microphone runs.
    Secret {
        down: Down,
    },
    /// The text is recorded.
    Text {
        down: Option<Down>,
    },
    /// The spoken instruction is recorded.
    Instruction {
        down: Option<Down>,
        instruction: Option<InstructionDown>,
    },
}

/// One exit before the circles have numbers.
struct Way {
    on: On,
    keys: Option<String>,
    steps: Vec<Step>,
    pieces: Option<PiecesOverride>,
    to: State,
}

impl Way {
    fn new(on: On, keys: &str, steps: Vec<Step>, to: State) -> Self {
        Self {
            on,
            keys: Some(keys.to_string()),
            steps,
            pieces: None,
            to,
        }
    }

    fn ending((steps, pieces): (Vec<Step>, Option<PiecesOverride>), on: On, keys: &str) -> Self {
        Self {
            on,
            keys: Some(keys.to_string()),
            steps,
            pieces,
            to: State::Rest,
        }
    }
}

/// What a combination registered during a recording is, besides the start
/// and hold shortcuts, which are registered all along.
#[derive(Debug, Clone)]
enum During {
    End(String),
    Instruction(String),
}

/// What a press during a recording does.
enum PressDoes {
    Ends(EndKey),
    Instructs(String),
    Nothing,
}

struct Lists<'a> {
    values: &'a ProfileValues,
    platform: KeyPlatform,
    /// Whether instruction keys cut a recording (`instruction_keys::taken`).
    instruction_taken: bool,
    /// The start and hold combinations registered all along, also where
    /// this system doesn't register one (the check says so): with whether
    /// each is tap-through.
    always: Vec<Always>,
    /// The ends and instruction keys registered during a recording, in the
    /// order `shortcut::profile_sync` registers them, also on Linux, which
    /// registers none of them.
    during: Vec<(String, During)>,
}

/// A start or hold combination.
struct Always {
    combo: String,
    tap_through: bool,
}

impl<'a> Lists<'a> {
    fn new(
        values: &'a ProfileValues,
        platform: KeyPlatform,
        library: KeyboardImplementation,
    ) -> Self {
        let instruction_taken = values.post_process_mode.allows();
        let keys_here = library != KeyboardImplementation::None;
        let always: Vec<Always> = if keys_here {
            crate::start_keys::bindings_to_register(&values.start_keys, &values.hold_keys)
                .into_iter()
                .map(|binding| {
                    let registration =
                        key_registration(&binding.id, &binding.current_binding, platform, library);
                    // A hold shortcut this system doesn't register is
                    // modelled as it is where it registers without handing
                    // its press on.
                    Always {
                        combo: binding.current_binding,
                        tap_through: registration == KeyRegistration::TapThrough,
                    }
                })
                .collect()
        } else {
            Vec::new()
        };
        let mut during: Vec<(String, During)> = Vec::new();
        if keys_here {
            let instruction_keys = if instruction_taken {
                values.instruction_keys.as_slice()
            } else {
                &[]
            };
            let mut wanted: Vec<(String, During)> = values
                .end_keys
                .iter()
                .map(|end| (end.shortcut.trim().to_string(), During::End(end.id.clone())))
                .collect();
            wanted.extend(instruction_keys.iter().map(|key| {
                (
                    key.shortcut.trim().to_string(),
                    During::Instruction(key.id.clone()),
                )
            }));
            let cancel = values
                .bindings
                .get("cancel")
                .map(|binding| binding.current_binding.clone());
            for (combo, what) in wanted {
                let taken = always
                    .iter()
                    .map(|always| &always.combo)
                    .chain(cancel.iter())
                    .chain(during.iter().map(|(taken, _)| taken))
                    .any(|taken| same_press(taken, &combo));
                if !taken {
                    during.push((combo, what));
                }
            }
        }
        Self {
            values,
            platform,
            instruction_taken,
            always,
            during,
        }
    }

    fn roles(&self, combo: &str) -> Roles {
        crate::start_keys::roles_for(self.values, combo, self.instruction_taken)
    }

    fn end_key(&self, id: &str) -> Option<EndKey> {
        self.values
            .end_keys
            .iter()
            .find(|end| end.id == id)
            .cloned()
    }

    /// The registered combinations that can be pressed during a recording
    /// while `held` are down, with what each press does in the text's
    /// recording, or in the instruction's (`instruction`).
    fn presses(&self, held: &[&str], instruction: bool) -> Vec<(String, PressDoes)> {
        let dictation = self.always.iter().map(|always| {
            let combo = &always.combo;
            let roles = self.roles(combo);
            let does = match (roles.instruction, roles.end) {
                // The coordinator: an instruction key's combination goes on
                // to the instruction, and during it means nothing.
                (Some(_), _) if instruction => PressDoes::Nothing,
                (Some(id), _) => PressDoes::Instructs(id),
                (None, Some(id)) => self
                    .end_key(&id)
                    .map_or(PressDoes::Nothing, PressDoes::Ends),
                (None, None) => PressDoes::Nothing,
            };
            (combo.clone(), does)
        });
        let during = self.during.iter().map(|(combo, what)| {
            let does = match what {
                During::End(id) => self.end_key(id).map_or(PressDoes::Nothing, PressDoes::Ends),
                During::Instruction(_) if instruction => PressDoes::Nothing,
                During::Instruction(id) => PressDoes::Instructs(id.clone()),
            };
            (combo.clone(), does)
        });
        dictation
            .chain(during)
            .filter(|(combo, _)| can_press(held.iter().copied(), combo))
            .collect()
    }

    /// The steps of an end with `end`'s values; in the instruction
    /// (`instruction`), or after a command that asks for post-processing
    /// (`asked`).
    fn end(
        &self,
        end: &EndKey,
        instruction: bool,
        asked: bool,
    ) -> (Vec<Step>, Option<PiecesOverride>) {
        let mode = self.values.post_process_mode;
        let post_process = if instruction {
            Some(Action::PostProcessWithInstruction)
        } else {
            mode.post_processes(asked || end.post_processes)
                .then_some(Action::PostProcess)
        };
        let mut steps = vec![Step::of(Action::StopRecording), Step::of(Action::Recognize)];
        let mut pieces = None;
        if let Some(action) = post_process {
            // The end's prompt only with its box "Post-process"
            // (`end_steps::steps_of`).
            let prompt = end.prompt_id.trim();
            steps.push(Step {
                prompt_id: (end.post_processes && !prompt.is_empty()).then(|| prompt.to_string()),
                earlier_dictations: end.send_context.then_some(true),
                ..Step::of(action)
            });
            if !end.send_collected_context {
                pieces = Some(PiecesOverride {
                    context: Some(RuleOverride {
                        along: Some(false),
                        ..RuleOverride::default()
                    }),
                    ..PiecesOverride::default()
                });
            }
        }
        steps.push(Step::of(Action::History));
        steps.push(Step::of(Action::Insert));
        let append = crate::append_text::for_value(&end.append_text);
        if !append.text.is_empty() {
            steps.push(Step::type_text(&append.text));
        }
        for key in append.keys {
            steps.push(Step::with_key(Action::SendKey, &key.name(self.platform)));
        }
        (steps, pieces)
    }

    fn hold_end(&self, hold_id: &str) -> EndKey {
        crate::end_keys::hold_end(self.values, hold_id).unwrap_or_default()
    }

    fn instruction_end(&self, id: &str) -> EndKey {
        crate::instruction_keys::instruction_end(self.values, id).unwrap_or_default()
    }

    /// The commands from outside and how each ends a recording.
    fn commands(&self) -> Vec<(&'static str, EndKey, bool)> {
        [(TOGGLE, false), (TOGGLE_POST_PROCESS, true)]
            .into_iter()
            .filter_map(|(name, post_process)| {
                let (binding, choice) =
                    crate::start_keys::remote_toggle(self.values, post_process)?;
                let end = crate::end_keys::resolve(self.values, &choice, &binding);
                Some((name, end, EndChoice::after_instruction_key(&choice)))
            })
            .collect()
    }

    fn ways(&self, state: &State) -> Vec<Way> {
        match state {
            State::Rest => self.at_rest(),
            State::Secret { down } => self.secret(down),
            State::Text { down } => self.recording_text(down.as_ref()),
            State::Instruction { down, instruction } => {
                self.recording_instruction(down.as_ref(), instruction.as_ref())
            }
        }
    }

    /// A tap-through hold shortcut is down and only the microphone runs:
    /// its hold time shows the recording, its release discards it and hands
    /// the key on, another of rest's keys does what it does at rest once
    /// the held key went on ([`OWN_KEY_IN_SECRET_DOES_ITS_OWN`]), any other
    /// key goes on with it, and a command shows the recording and ends it
    /// (`coordinator_effects`: a stop of a secret recording shows it first).
    fn secret(&self, down: &Down) -> Vec<Way> {
        let pass = |key: &str| Step::with_key(Action::PassKey, key);
        let discard = || vec![Step::of(Action::DiscardRecording), pass(&down.combo)];
        let mut ways = vec![
            Way::new(
                On::Time,
                &down.combo,
                vec![Step::of(Action::RevealRecording)],
                State::Text {
                    down: Some(down.long()),
                },
            ),
            Way::new(On::Release, &down.combo, discard(), State::Rest),
        ];
        if OWN_KEY_IN_SECRET_DOES_ITS_OWN {
            for way in self.at_rest() {
                let pressed = way.keys.as_deref().unwrap_or_default();
                if way.on != On::Press || !can_press([down.combo.as_str()], pressed) {
                    continue;
                }
                let mut steps = discard();
                steps.extend(way.steps);
                ways.push(Way { steps, ..way });
            }
        }
        ways.push(Way::new(
            On::Press,
            OTHER_KEY,
            vec![
                Step::of(Action::DiscardRecording),
                pass(&down.combo),
                pass(OTHER_KEY),
            ],
            State::Rest,
        ));
        for (name, end, asked) in self.commands() {
            let (mut steps, pieces) = self.end(&end, false, asked);
            steps.insert(0, Step::of(Action::RevealRecording));
            ways.push(Way::ending((steps, pieces), On::Command, name));
        }
        ways
    }

    fn at_rest(&self) -> Vec<Way> {
        let mut ways = Vec::new();
        for always in &self.always {
            let (combo, tap_through) = (&always.combo, &always.tap_through);
            let roles = self.roles(combo);
            let start = || vec![Step::of(Action::StartRecording)];
            let down = |hold_id: &String, timer| Down {
                combo: combo.clone(),
                hold_id: hold_id.clone(),
                timer: Some(timer),
            };
            let (steps, to) = match (&roles.start, &roles.hold) {
                (Some(_), Some(hold_id)) => (
                    start(),
                    State::Text {
                        down: Some(down(hold_id, Short::Locks)),
                    },
                ),
                (Some(_), None) => (start(), State::Text { down: None }),
                (None, Some(hold_id)) if *tap_through => (
                    vec![Step::of(Action::StartSecret)],
                    State::Secret {
                        down: down(hold_id, Short::Discards),
                    },
                ),
                (None, Some(hold_id)) => (
                    start(),
                    State::Text {
                        down: Some(down(hold_id, Short::Discards)),
                    },
                ),
                (None, None) => continue,
            };
            ways.push(Way::new(On::Press, combo, steps, to));
        }
        for (name, _, _) in self.commands() {
            ways.push(Way::new(
                On::Command,
                name,
                vec![Step::of(Action::StartRecording)],
                State::Text { down: None },
            ));
        }
        ways
    }

    /// The way of `down`'s release within its hold time, and of the time.
    fn short_ways(&self, down: &Down, short: Short, after_short: State, long: State) -> [Way; 2] {
        let steps = match short {
            Short::Locks => Vec::new(),
            Short::Discards => vec![Step::of(Action::DiscardRecording)],
        };
        let to = match short {
            Short::Locks => after_short,
            Short::Discards => State::Rest,
        };
        [
            Way::new(On::Release, &down.combo, steps, to),
            Way::new(On::Time, &down.combo, Vec::new(), long),
        ]
    }

    fn recording_text(&self, down: Option<&Down>) -> Vec<Way> {
        let mut ways = Vec::new();
        let here = State::Text {
            down: down.cloned(),
        };
        if let Some(down) = down {
            match down.timer {
                Some(short) => ways.extend(self.short_ways(
                    down,
                    short,
                    State::Text { down: None },
                    State::Text {
                        down: Some(down.long()),
                    },
                )),
                None => ways.push(Way::ending(
                    self.end(&self.hold_end(&down.hold_id), false, false),
                    On::Release,
                    &down.combo,
                )),
            }
        }
        let held: Vec<&str> = down.iter().map(|down| down.combo.as_str()).collect();
        for (combo, does) in self.presses(&held, false) {
            ways.push(match does {
                PressDoes::Instructs(id) => Way::new(
                    On::Press,
                    &combo,
                    vec![
                        Step::of(Action::StopRecording),
                        Step::of(Action::Recognize),
                        Step::of(Action::StartInstruction),
                    ],
                    State::Instruction {
                        down: down.map(Down::in_instruction),
                        instruction: Some(InstructionDown {
                            combo: combo.clone(),
                            id,
                            timer: true,
                        }),
                    },
                ),
                PressDoes::Ends(end) => {
                    Way::ending(self.end(&end, false, false), On::Press, &combo)
                }
                PressDoes::Nothing => Way::new(On::Press, &combo, Vec::new(), here.clone()),
            });
        }
        for (name, end, asked) in self.commands() {
            ways.push(Way::ending(self.end(&end, false, asked), On::Command, name));
        }
        ways
    }

    fn recording_instruction(
        &self,
        down: Option<&Down>,
        instruction: Option<&InstructionDown>,
    ) -> Vec<Way> {
        let mut ways = Vec::new();
        let here = State::Instruction {
            down: down.cloned(),
            instruction: instruction.cloned(),
        };
        if let Some(key) = instruction {
            if key.timer {
                ways.push(Way::new(
                    On::Time,
                    &key.combo,
                    Vec::new(),
                    State::Instruction {
                        down: down.cloned(),
                        instruction: Some(InstructionDown {
                            timer: false,
                            ..key.clone()
                        }),
                    },
                ));
                ways.push(Way::new(
                    On::Release,
                    &key.combo,
                    Vec::new(),
                    State::Instruction {
                        down: down.cloned(),
                        instruction: None,
                    },
                ));
            } else {
                ways.push(Way::ending(
                    self.end(&self.instruction_end(&key.id), true, true),
                    On::Release,
                    &key.combo,
                ));
            }
        }
        if let Some(down) = down {
            match (instruction, down.timer) {
                // While the instruction key is down, the end is its own
                // (today's coordinator); only this combination ends (519 a).
                (Some(key), _) => {
                    ways.push(Way::new(
                        On::Release,
                        &down.combo,
                        Vec::new(),
                        State::Instruction {
                            down: None,
                            instruction: Some(key.clone()),
                        },
                    ));
                    if down.timer.is_some() {
                        ways.push(Way::new(
                            On::Time,
                            &down.combo,
                            Vec::new(),
                            State::Instruction {
                                down: Some(down.long()),
                                instruction: Some(key.clone()),
                            },
                        ));
                    }
                }
                (None, Some(short)) => ways.extend(self.short_ways(
                    down,
                    short,
                    State::Instruction {
                        down: None,
                        instruction: None,
                    },
                    State::Instruction {
                        down: Some(down.long()),
                        instruction: None,
                    },
                )),
                (None, None) => ways.push(Way::ending(
                    self.end(&self.hold_end(&down.hold_id), true, true),
                    On::Release,
                    &down.combo,
                )),
            }
        }
        let held: Vec<&str> = down
            .map(|down| down.combo.as_str())
            .into_iter()
            .chain(instruction.map(|key| key.combo.as_str()))
            .collect();
        for (combo, does) in self.presses(&held, true) {
            ways.push(match does {
                PressDoes::Ends(end) => Way::ending(self.end(&end, true, true), On::Press, &combo),
                PressDoes::Instructs(_) | PressDoes::Nothing => {
                    Way::new(On::Press, &combo, Vec::new(), here.clone())
                }
            });
        }
        for (name, end, _) in self.commands() {
            ways.push(Way::ending(self.end(&end, true, true), On::Command, name));
        }
        ways
    }

    /// Every state reached from rest, as a workflow before merging.
    fn workflow(&self, hold_ms: u64) -> Workflow {
        let mut numbers: HashMap<State, u32> = HashMap::from([(State::Rest, REST)]);
        let mut queue = VecDeque::from([State::Rest]);
        let mut workflow = Workflow::new(hold_ms);
        while let Some(state) = queue.pop_front() {
            let from = numbers[&state];
            for way in self.ways(&state) {
                let to = match numbers.get(&way.to) {
                    Some(nr) => *nr,
                    None => {
                        let nr = numbers.len() as u32;
                        numbers.insert(way.to.clone(), nr);
                        queue.push_back(way.to);
                        nr
                    }
                };
                workflow.exits.push(Exit {
                    id: format!("g{}", workflow.exits.len() + 1),
                    from,
                    on: way.on,
                    keys: way.keys,
                    ms: None,
                    to,
                    steps: way.steps,
                    pieces: way.pieces,
                    extra: Default::default(),
                });
            }
        }
        workflow
    }
}

/// The steps of an end with `end`'s values in `values` on `platform`, in
/// the instruction (`instruction`) or after a command that asks for
/// post-processing (`asked`): for comparing the coordinator's ends with
/// the workflow's.
#[cfg(test)]
pub(crate) fn end_steps(
    values: &ProfileValues,
    platform: KeyPlatform,
    end: &EndKey,
    instruction: bool,
    asked: bool,
) -> Vec<Step> {
    Lists::new(values, platform, KeyboardImplementation::HandyKeys)
        .end(end, instruction, asked)
        .0
}
