//! A workflow whose boxes at rest a person takes down on the page
//! "Workflow", one after the other, until none is left, the whole way the
//! app goes: the change (`stored::edit_layer`), the settings as stored
//! (`stored::settle`), the shortcuts registered (`registration::
//! registered_now`), the coordinator that hears them with the run beside
//! it, and what comes of a recording. After every step the keys are
//! pressed: every box of the picture (`view`) does what it says and leads
//! where it leads, a grey one does nothing, and no key does anything the
//! picture doesn't show, so what is expected comes from the picture, never
//! from the lists of keys. On every system with every keyboard library.
//!
//! [`played`] takes any settings; a workflow built up box by box can be
//! played the same way.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use super::today::HOLD_MS;
use super::workflow_proof::{facts, library_name, system_name, LIBRARIES, SYSTEMS};
use super::workflow_states::app::{rules_decide, worked_out, workflow_for};
use super::workflow_states::Desk;
use super::*;
use crate::append_text::KeyPlatform;
use crate::end_keys::EndKey;
use crate::key_combo::registration::{key_registration, KeyRegistration};
use crate::profile_layers::Scope;
use crate::profiles::{ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::{AppSettings, KeyboardImplementation, ShortcutBinding};
use crate::start_keys::StartKey;
use crate::workflow::diagram::{WorkflowDiagram, WorkflowMoves, WorkflowState, WorkflowTransition};
use crate::workflow::edit::Edit;
use crate::workflow::registration::{library_takes, registered_now};
use crate::workflow::runnable::Lacks;
use crate::workflow::templates::Template;
use crate::workflow::view::{view, view_by, WorkflowView};
use crate::workflow::{stored, Kept, KeptWorkflows, On, Workflow, OTHER_KEY, REST};

/// A key no list names.
pub(super) const ANOTHER_KEY: &str = "f20";
/// Before a press: past the debounce of the one before it.
const APART: u64 = 40;
/// Before a release: a key let go of right after a hold time of another one
/// was down for less than its own.
const LET_GO_AFTER: u64 = 5;

/// A key down: its combination, since when, and the binding its press came
/// under, none where nothing of DanyWhere's heard it.
#[derive(Clone)]
struct Down {
    combo: String,
    since: u64,
    binding: Option<ShortcutBinding>,
}

/// The coordinator, for a test that looks into it: while the rules decide it
/// stands still, and what it says then is about nothing.
#[derive(Clone)]
pub(super) struct Older {
    state: CoordinatorState,
    decides: bool,
}

impl std::ops::Deref for Older {
    type Target = CoordinatorState;
    fn deref(&self) -> &CoordinatorState {
        assert!(self.decides, "the rules decide at this keyboard");
        &self.state
    }
}

impl std::ops::DerefMut for Older {
    fn deref_mut(&mut self) -> &mut CoordinatorState {
        assert!(self.decides, "the rules decide at this keyboard");
        &mut self.state
    }
}

/// The keyboard before whoever decides in the app ([`rules_decide`]); cloned,
/// it goes on from where it is. By the rules it stands before a [`Desk`], the
/// app's whole way. For the coordinator (`DecidedBy::Coordinator
/// .while_it_decides`) the shortcuts are registered here as the app registers
/// them.
#[derive(Clone)]
pub(super) struct Keyboard {
    /// Where the rules decide.
    desk: Option<Box<Desk>>,
    pub(super) settings: Rc<AppSettings>,
    pub(super) kept: Arc<Kept>,
    /// The profile whose keys apply.
    layer: &'static str,
    /// Whether an end shortcut's press comes without the key it came as.
    by_name: bool,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    /// What is registered at rest and while a recording shows.
    pub(super) at_rest: Rc<Vec<ShortcutBinding>>,
    pub(super) recording: Rc<Vec<ShortcutBinding>>,
    /// What is registered in each other circle without a recording.
    states: Rc<BTreeMap<u32, Vec<ShortcutBinding>>>,
    state: Older,
    t0: Instant,
    now: u64,
    down: Vec<Down>,
    /// The tap-through press handy-keys holds back.
    held_back: Option<String>,
    grace_until: Option<u64>,
    pub(super) did: Vec<String>,
    /// The keys that reached the app in front.
    pub(super) reached: Vec<String>,
    /// A stopped recording is worked on until told otherwise.
    works_on: bool,
}

/// What the app registers for `settings`, as the keyboard library takes it.
pub(super) fn registered(
    settings: &AppSettings,
    kept: &Kept,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    recording: bool,
) -> Vec<ShortcutBinding> {
    registered_from(settings, kept, platform, library, recording, REST)
}

/// [`registered`] while the workflow is in `circle`, one without a
/// recording.
fn registered_from(
    settings: &AppSettings,
    kept: &Kept,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    recording: bool,
    circle: u32,
) -> Vec<ShortcutBinding> {
    let starting =
        crate::start_keys::bindings_to_register(&settings.start_keys, &settings.hold_keys);
    registered_now(
        starting, settings, recording, circle, platform, library, kept,
    )
    .into_values()
    .filter(|binding| {
        key_registration(&binding.id, &binding.current_binding, platform, library).registers()
            && library_takes(&binding.current_binding, library)
    })
    .collect()
}

impl Keyboard {
    pub(super) fn new(
        settings: &AppSettings,
        platform: KeyPlatform,
        library: KeyboardImplementation,
    ) -> Self {
        let kept = workflow_for(rules_decide(), settings, platform, library);
        Self::with(settings, kept, platform, library)
    }

    /// [`Self::new`] with the workflow of `settings`, worked out before as
    /// this app has it.
    pub(super) fn with(
        settings: &AppSettings,
        kept: Arc<Kept>,
        platform: KeyPlatform,
        library: KeyboardImplementation,
    ) -> Self {
        assert!(kept.runs, "the workflow runs");
        // One that was worked out for whoever doesn't decide is not this app's.
        let by_rules = rules_decide();
        let kept = match crate::workflow::complete::is_marked(&kept.made.workflow) == by_rules {
            true => kept,
            false => workflow_for(by_rules, settings, platform, library),
        };
        let desk = by_rules.then(|| {
            let mut desk = Desk::new(settings, platform, library);
            desk.tells_passes = true;
            Box::new(desk)
        });
        let on = |recording| Rc::new(registered(settings, &kept, platform, library, recording));
        Self {
            desk,
            at_rest: on(false),
            recording: on(true),
            states: Rc::new(
                kept.idle
                    .iter()
                    .filter(|circle| **circle != REST)
                    .map(|&circle| {
                        let there =
                            registered_from(settings, &kept, platform, library, false, circle);
                        (circle, there)
                    })
                    .collect(),
            ),
            settings: Rc::new(settings.clone()),
            kept,
            layer: DEFAULT_PROFILE_ID,
            by_name: false,
            platform,
            library,
            state: Older {
                state: CoordinatorState::new(),
                decides: !by_rules,
            },
            t0: Instant::now(),
            now: 0,
            down: Vec::new(),
            held_back: None,
            grace_until: None,
            did: Vec::new(),
            reached: Vec::new(),
            works_on: false,
        }
    }

    fn at(&self) -> Instant {
        self.t0 + Duration::from_millis(self.now)
    }

    /// `does` at the desk and what came of it, where the rules decide.
    fn at_the_desk(&mut self, does: impl FnOnce(&mut Desk)) -> bool {
        let Some(desk) = &mut self.desk else {
            return false;
        };
        desk.busy = self.works_on;
        does(desk);
        self.now = desk.now;
        self.did.append(&mut desk.did());
        self.reached.append(&mut desk.reached());
        true
    }

    /// What is registered now at the desk, where the rules decide.
    pub(super) fn at_the_desk_registered(&self) -> Option<Vec<String>> {
        self.desk.as_ref().map(|desk| desk.keys())
    }

    /// How often whoever decides came apart ([`Desk::differed`]).
    pub(super) fn differed(&self) -> u32 {
        match &self.desk {
            Some(desk) => desk.differed(),
            None => self.state.follow.differed,
        }
    }

    /// The last of them in words, where the coordinator decides.
    pub(super) fn last_difference(&self) -> Option<String> {
        match &self.desk {
            Some(_) => None,
            None => self.state.follow.last_difference.clone(),
        }
    }

    /// The dictation at work is done.
    pub(super) fn finishes(&mut self) {
        self.works_on = false;
        if self.at_the_desk(Desk::finish) {
            return;
        }
        let next = self.state.on_processing_finished();
        self.took(next);
        self.state.settle_follow();
    }

    /// The offer of "Insert" that stands now.
    pub(super) fn offer(&mut self) -> Option<u32> {
        if let Some(desk) = &self.desk {
            return desk.offer();
        }
        let at = self.at();
        self.state.look_at_offer(at, true);
        self.state.offering.stands
    }

    pub(super) fn hears(&self, combo: &str) -> Option<ShortcutBinding> {
        if let Some(desk) = &self.desk {
            return desk.hears(combo);
        }
        let circle = self.state.follow.standing().circle_of(&self.kept);
        let registered: &[ShortcutBinding] = if self.state.phase().records_shown() {
            &self.recording
        } else {
            self.states.get(&circle).unwrap_or(&self.at_rest)
        };
        registered
            .iter()
            .find(|binding| crate::key_sides::identical_press(&binding.current_binding, combo))
            .cloned()
    }

    fn edge(&mut self) {
        let at = self.at();
        self.state.follow.offer_in(
            Some(self.kept.clone()),
            Some(self.layer.to_string()),
            Some(at),
        );
    }

    fn input(&self, id: &str, combo: &str, pressed: bool) -> InputEvent {
        InputEvent {
            binding_id: id.to_string(),
            hotkey_string: combo.to_string(),
            is_pressed: pressed,
            hold_threshold: Duration::from_millis(HOLD_MS),
            external: None,
            received_at: self.at(),
            roles: if pressed {
                crate::workflow::roles::roles(&self.kept, &self.settings, id)
            } else {
                Roles::default()
            },
        }
    }

    fn took(&mut self, effect: Option<Effect>) {
        let Some(effect) = effect else {
            return;
        };
        self.state.follow.saw(&effect);
        let mut did = |what: &str| self.did.push(what.to_string());
        match effect {
            Effect::Start { binding_id, .. } => {
                did("start_recording");
                self.state.on_start_result(&binding_id, true);
            }
            Effect::StartInstruction { binding_id, .. } => {
                did("start_instruction");
                self.state.on_start_result(&binding_id, true);
            }
            Effect::StartSecret { binding_id, .. } => {
                did("start_secret");
                self.state.on_start_result(&binding_id, true);
            }
            Effect::Reveal { .. } => did("reveal_recording"),
            Effect::DiscardSecret { .. } | Effect::Discard { .. } => did("discard_recording"),
            Effect::BeginInstruction { .. } => {
                did("start_instruction");
                self.state.on_instruction_result(true);
            }
            Effect::Cancel(_) => did("cancel"),
            Effect::TellStartHeld { .. } => unreachable!("no start is held off here"),
            Effect::Stop { end, .. } => {
                did(&format!("stop_recording as {end:?}"));
                if self.works_on {
                    return;
                }
                let next = self.state.on_processing_finished();
                self.took(next);
            }
        }
    }

    /// Time passes until `ms`: a held-back press turns out held, a
    /// release's grace runs out.
    pub(super) fn until(&mut self, ms: u64) {
        if self.at_the_desk(|desk| desk.until(ms)) {
            return;
        }
        let held = self.held_back.clone().and_then(|combo| {
            let down = self.down.iter().find(|down| down.combo == combo)?;
            (down.since + HOLD_MS <= ms).then(|| (down.clone(), down.since + HOLD_MS))
        });
        if let Some((down, at)) = held {
            self.held_back = None;
            self.now = at;
            self.tap_through(&down, TapThroughPhase::Held);
        }
        self.now = self.now.max(ms);
        if self.grace_until.is_some_and(|until| until <= ms) {
            self.grace_until = None;
            while let Some(effect) = self.state.on_grace_expired() {
                self.took(Some(effect));
            }
        }
        self.state.settle_follow();
    }

    fn tap_through(&mut self, down: &Down, phase: TapThroughPhase) {
        self.edge();
        let id = &down.binding.as_ref().expect("heard").id;
        let mut input = self.input(id, &down.combo, phase == TapThroughPhase::Pressed);
        input.is_pressed = matches!(phase, TapThroughPhase::Pressed | TapThroughPhase::Held);
        let at = self.at();
        let effect = self.state.on_tap_through(input, phase, at);
        if matches!(phase, TapThroughPhase::Released | TapThroughPhase::Tapped) {
            self.grace_until = Some(self.now + RELEASE_GRACE.as_millis() as u64);
        }
        self.took(effect);
        if phase == TapThroughPhase::Tapped {
            self.did.push("pass_key".to_string());
            self.reached.push(down.combo.clone());
        }
    }

    /// Another key goes down before a held-back press's hold time: handy-keys
    /// hands that press to the app in front.
    fn interrupt(&mut self) {
        if let Some(combo) = self.held_back.take() {
            let down = self.down.iter().find(|down| down.combo == combo).cloned();
            self.tap_through(&down.expect("held back is down"), TapThroughPhase::Tapped);
        }
    }

    pub(super) fn press(&mut self, combo: &str) {
        if self.at_the_desk(|desk| desk.press_after(APART, combo)) {
            let binding = self.desk.as_ref().and_then(|desk| desk.binding_of(combo));
            self.down.push(Down {
                combo: combo.to_string(),
                since: self.now,
                binding,
            });
            return;
        }
        self.until(self.now + APART);
        self.interrupt();
        let binding = self.hears(combo);
        let down = Down {
            combo: combo.to_string(),
            since: self.now,
            binding: binding.clone(),
        };
        self.down.push(down.clone());
        let Some(binding) = binding else {
            self.reached.push(combo.to_string());
            return;
        };
        let through = key_registration(
            &binding.id,
            &binding.current_binding,
            self.platform,
            self.library,
        ) == KeyRegistration::TapThrough;
        if through && !self.state.tap_through_paused() {
            self.held_back = Some(combo.to_string());
            self.tap_through(&down, TapThroughPhase::Pressed);
        } else {
            self.edge();
            let at = self.at();
            let effect = if let Some(id) = crate::end_keys::end_id_of(&binding.id) {
                let key = if self.by_name { "" } else { combo };
                let hold = Duration::from_millis(HOLD_MS);
                self.state.on_end_key_edge(id, key, true, hold, at)
            } else if let Some(id) = crate::instruction_keys::instruction_id_of(&binding.id) {
                let hold = Duration::from_millis(HOLD_MS);
                self.state.on_instruction_key(id, combo, true, at, hold)
            } else {
                let input = self.input(&binding.id, combo, true);
                self.state.on_input(input, at)
            };
            self.took(effect);
        }
        self.state.settle_follow();
    }

    pub(super) fn release(&mut self, combo: &str) {
        let by_rules = self.at_the_desk(|desk| {
            desk.release_after(LET_GO_AFTER, combo);
            desk.settles();
        });
        if !by_rules {
            self.until(self.now + LET_GO_AFTER);
        }
        let Some(index) = self.down.iter().rposition(|down| down.combo == combo) else {
            panic!("{combo} isn't down");
        };
        let down = self.down.remove(index);
        if by_rules {
            return;
        }
        if let Some(binding) = &down.binding {
            let through = key_registration(
                &binding.id,
                &binding.current_binding,
                self.platform,
                self.library,
            ) == KeyRegistration::TapThrough;
            if self.held_back.as_deref() == Some(combo) {
                self.held_back = None;
                self.tap_through(&down, TapThroughPhase::Tapped);
            } else if through && down.since + HOLD_MS <= self.now {
                self.tap_through(&down, TapThroughPhase::Released);
            } else {
                self.edge();
                let at = self.at();
                let effect = if let Some(id) = crate::end_keys::end_id_of(&binding.id) {
                    let key = if self.by_name { "" } else { combo };
                    let hold = Duration::from_millis(HOLD_MS);
                    self.state.on_end_key_edge(id, key, false, hold, at)
                } else if let Some(id) = crate::instruction_keys::instruction_id_of(&binding.id) {
                    let hold = Duration::from_millis(HOLD_MS);
                    self.state.on_instruction_key(id, combo, false, at, hold)
                } else {
                    let input = self.input(&binding.id, combo, false);
                    self.state.on_input(input, at)
                };
                self.grace_until = Some(self.now + RELEASE_GRACE.as_millis() as u64);
                self.took(effect);
            }
        }
        self.until(self.now + RELEASE_GRACE.as_millis() as u64 + 1);
    }

    /// Escape, the overlay or the tray cancels.
    pub(super) fn cancel(&mut self) {
        self.until(self.now + APART);
        if self.at_the_desk(|desk| desk.command(Command::Cancel)) {
            return;
        }
        let effect = self.state.on_cancel();
        self.took(Some(effect));
        self.state.settle_follow();
    }

    /// The command `name` comes from outside.
    fn command(&mut self, name: &str) {
        if self.at_the_desk(|desk| desk.commanded(name)) {
            return;
        }
        self.until(self.now + APART);
        let post_process = name == crate::workflow::TOGGLE_POST_PROCESS;
        let name = crate::workflow::commands::name_of(post_process);
        let command = crate::workflow::commands::read(&self.kept.made, name);
        let binding_id = command.binding_id.clone().expect("the command starts");
        self.edge();
        let at = self.at();
        let mut input = self.input(&binding_id, name, true);
        input.external = Some(External::Command(command));
        input.roles = Roles::default();
        let effect = self.state.on_input(input, at);
        self.took(effect);
        self.state.settle_follow();
    }

    /// `transition` of the picture happens.
    fn play(&mut self, transition: &WorkflowTransition) {
        match transition.on {
            WorkflowMoves::Press if transition.keys == OTHER_KEY => self.press(ANOTHER_KEY),
            WorkflowMoves::Press => self.press(&transition.keys),
            WorkflowMoves::Release => self.release(&transition.keys),
            WorkflowMoves::Time => {
                let down = self
                    .down
                    .iter()
                    .find(|down| down.combo == transition.keys)
                    .unwrap_or_else(|| panic!("{} isn't down", transition.keys));
                self.until(down.since + HOLD_MS);
            }
        }
    }

    /// The keys down for the run.
    pub(super) fn down_for_the_run(&self) -> Vec<String> {
        match &self.desk {
            Some(desk) => desk.held(),
            None => self.state.follow.standing().held,
        }
    }

    /// Whether a recording runs, and whether it shows.
    pub(super) fn phase(&self) -> (bool, bool) {
        let phase = match &self.desk {
            Some(desk) => desk.phase(),
            None => self.state.phase(),
        };
        (
            matches!(phase, DictationPhase::Recording { .. }),
            phase.records_shown(),
        )
    }
}

/// What `transition` says happens, as [`Keyboard::did`] names it.
pub(super) fn says(transition: &WorkflowTransition, kept: &Kept) -> Vec<String> {
    let has = |action: &str| transition.steps.iter().any(|step| step.action == action);
    transition
        .steps
        .iter()
        .filter_map(|step| match step.action.as_str() {
            "stop_recording" if has("start_instruction") => None,
            "stop_recording" => {
                let exit = transition.exit.as_ref()?;
                let crate::workflow::Origin::Ends(end) = kept.made.origins.get(exit)? else {
                    return Some("stop_recording as nothing".to_string());
                };
                Some(format!("stop_recording as {end:?}"))
            }
            "start_recording" if has("start_instruction") => None,
            // The other key itself goes on to the app in front, which
            // `Keyboard::reached` tells.
            "pass_key" if step.key.as_deref() == Some(OTHER_KEY) => None,
            action @ ("start_recording" | "start_secret" | "reveal_recording"
            | "discard_recording" | "pass_key" | "start_instruction") => Some(action.to_string()),
            _ => None,
        })
        .collect()
}

/// The recording's phase after `transition` from `before`: whether one
/// runs, and whether it shows.
pub(super) fn leads_to(transition: &WorkflowTransition, before: (bool, bool)) -> (bool, bool) {
    transition
        .steps
        .iter()
        .fold(before, |phase, step| match step.action.as_str() {
            "start_secret" => (true, false),
            "start_recording" | "start_instruction" | "reveal_recording" => (true, true),
            "discard_recording" | "stop_recording" => (false, false),
            _ => phase,
        })
}

/// What a play of the picture came to.
#[derive(Default)]
pub(super) struct Played {
    /// The boxes pressed, and how many of them grey.
    pub(super) boxes: usize,
    pub(super) grey: usize,
    /// The boxes no way leads to that passes no grey one.
    out_of_reach: usize,
    /// The keys [`only_after_a_command`].
    pub(super) after_a_command: BTreeSet<String>,
    /// The boxes [`tapped_before_it`].
    pub(super) tapped_before: Vec<String>,
    /// Each difference: the picture, the keyboard.
    pub(super) wrong: Vec<String>,
}

/// The key of `combo` its modifiers go with.
pub(super) fn main_key(combo: &str) -> &str {
    combo.rsplit('+').next().unwrap_or(combo)
}

pub(super) fn named(diagram: &WorkflowDiagram, transition: &WorkflowTransition) -> String {
    let state = &diagram.states[transition.from as usize];
    format!(
        "circle {} with {:?} down: {:?} {}",
        state.circle, state.held, transition.on, transition.keys
    )
}

/// The one known exception to "no key is held back that the picture doesn't
/// show": a key of a recording that only a command from outside begins
/// (`--toggle-transcription`), which the picture doesn't draw. What is
/// registered during a recording are the keys of all its circles
/// (`registration::recording_bindings_of`), whichever way it began, so such
/// a key is held back in a recording a key began too, and does nothing.
fn only_after_a_command(kept: &Kept, diagram: &WorkflowDiagram, combo: &str) -> bool {
    let drawn: BTreeSet<u32> = diagram.states.iter().map(|state| state.circle).collect();
    let phases = crate::workflow::phases_of(&kept.made.workflow);
    kept.made.workflow.exits.iter().any(|exit| {
        exit.on == On::Press
            && exit.keys.as_deref() == Some(combo)
            && !drawn.contains(&exit.from)
            && phases.contains_key(&exit.from)
    })
}

/// The one known exception to "a box does what it says": the picture shows a
/// box the run doesn't reach there. On macOS handy-keys holds the key of a
/// secret recording back; as another key goes down it hands that press to the
/// app in front and says that it was a tap, so the run is at rest when the
/// press of the other key comes. Where that one has no box at rest any more,
/// its box beside the key held back begins nothing, though it is drawn.
/// `here` is the keyboard before the press of `transition`, `after` after it.
fn tapped_before_it(
    here: &Keyboard,
    after: &Keyboard,
    transition: &WorkflowTransition,
    says: &[String],
) -> bool {
    let keys = &transition.keys;
    let mut at_rest = here.kept.made.workflow.exits_from(REST);
    let same = |of: &str| crate::key_sides::same_press(of, keys);
    let held_back = here.down.last().zip(here.desk.as_ref());
    let held_back = held_back.is_some_and(|(down, desk)| {
        let ms = |one: &ShortcutBinding| desk.shared.app().holds_back(one);
        let ms = down.binding.as_ref().and_then(ms);
        ms.is_some_and(|ms| after.now < down.since + ms)
    });
    (here.platform, here.library) == (KeyPlatform::Macos, KeyboardImplementation::HandyKeys)
        && (transition.on, here.phase()) == (WorkflowMoves::Press, (true, false))
        && keys != OTHER_KEY
        && held_back
        && !at_rest.any(|exit| exit.on == On::Press && exit.keys.as_deref().is_some_and(same))
        && matches!(says, [dropped, passed, starts]
            if dropped == "discard_recording" && passed == "pass_key" && starts.starts_with("start_"))
        && after.did == says[..2]
        && after.reached.contains(keys)
        && after.desk.as_ref().and_then(|desk| desk.in_circle()) == Some(REST)
}

/// Every key [`only_after_a_command`] on macOS and Windows; Linux registers
/// none during a recording. The template's key that starts a spoken
/// instruction is the only box left at rest then.
const HELD_BACK_AFTER_A_COMMAND: [&str; 6] = [
    "OneKeyAsSpoken, the first box first, 1 gone: ctrl+space",
    "OneKeyAsSpoken, the first box first, 1 gone: tab",
    "OneKeyTapPostProcesses, the first box first, 1 gone: ctrl+space",
    "OneKeyTapPostProcesses, the first box first, 1 gone: tab",
    "SeparateKeys, the first box first, 2 gone: ctrl+space",
    "SeparateKeys, the first box first, 2 gone: tab",
];

/// The states of the picture a command from outside leads to at rest, by
/// circles the picture may not draw: each with the keyboard there. A key no
/// box of a circle it passes names isn't pressed.
fn led_to_by_commands(start: &Keyboard, diagram: &WorkflowDiagram) -> BTreeMap<u32, Keyboard> {
    let workflow = &start.kept.made.workflow;
    let mut found = BTreeMap::new();
    let mut passed: BTreeSet<(u32, Vec<String>)> = BTreeSet::new();
    let mut queue: VecDeque<(u32, Vec<String>, Keyboard)> = VecDeque::new();
    for exit in workflow
        .exits_from(REST)
        .filter(|exit| exit.on == On::Command)
    {
        let mut keyboard = start.clone();
        keyboard.command(exit.keys.as_deref().unwrap_or_default());
        queue.push_back((exit.to, Vec::new(), keyboard));
    }
    while let Some((circle, held, here)) = queue.pop_front() {
        if circle == REST || !passed.insert((circle, held.clone())) {
            continue;
        }
        let drawn = |state: &WorkflowState| state.circle == circle && state.held == held;
        if let Some(index) = diagram.states.iter().position(drawn) {
            found.insert(index as u32, here);
            continue;
        }
        for exit in workflow.exits_from(circle) {
            let keys = exit.keys.clone().unwrap_or_default();
            let down = held.iter().position(|key| main_key(key) == main_key(&keys));
            let mut keyboard = here.clone();
            let mut then = held.clone();
            match (&exit.on, down) {
                (On::Press, None) if here.hears(&keys).is_some() => {
                    keyboard.press(&keys);
                    then.push(keys);
                    then.sort();
                }
                (On::Release, Some(at)) => {
                    keyboard.release(&then.remove(at));
                }
                (On::Time, Some(at)) => {
                    let since = here.down.iter().find(|down| down.combo == held[at]);
                    keyboard.until(since.expect("it is down").since + HOLD_MS);
                }
                _ => continue,
            }
            queue.push_back((exit.to, then, keyboard));
        }
    }
    found
}

/// Whether the run follows `keys` in `state` and the picture has no box for
/// their release there.
fn no_release(keyboard: &Keyboard, diagram: &WorkflowDiagram, state: u32, keys: &String) -> bool {
    let mut ways = diagram.transitions.iter();
    let is_it = |way: &WorkflowTransition| {
        way.from == state && way.on == WorkflowMoves::Release && way.keys == *keys
    };
    keyboard.down_for_the_run().contains(keys) && !ways.any(is_it)
}

/// The keys `keyboard` has down that the picture doesn't draw as down in
/// `state`, since they may be up there as well, but the run follows or the
/// picture has a box for.
/// Each with whether its hold time has passed.
fn maybe_up(keyboard: &Keyboard, diagram: &WorkflowDiagram, state: u32) -> Vec<(String, bool)> {
    let held = &diagram.states[state as usize].held;
    let named = |keys: &String| {
        let mut ways = diagram.transitions.iter();
        no_release(keyboard, diagram, state, keys)
            || ways
                .any(|way| way.from == state && way.on != WorkflowMoves::Press && way.keys == *keys)
    };
    let down = keyboard.down.iter();
    let mut loose: Vec<(String, bool)> = down
        .filter(|down| !held.contains(&down.combo) && named(&down.combo))
        .map(|down| (down.combo.clone(), down.since + HOLD_MS <= keyboard.now))
        .collect();
    loose.sort();
    loose
}

/// Where the run is that a box led to `state`: one drawn with a key down that
/// is up already only waits for it, and the run goes on from there by itself,
/// as it does where the keys pressed on the way took a key past its hold time.
fn gone_on(diagram: &WorkflowDiagram, mut state: u32, keyboard: &Keyboard) -> u32 {
    let down = |keys: &String| keyboard.down.iter().find(|down| down.combo == *keys);
    for _ in &diagram.states {
        let held = &diagram.states[state as usize].held;
        let mut ways = diagram.transitions.iter();
        let over = ways.find(|way| {
            way.from == state
                && held.contains(&way.keys)
                && match way.on {
                    WorkflowMoves::Release => down(&way.keys).is_none(),
                    WorkflowMoves::Time => {
                        down(&way.keys).is_some_and(|down| down.since + HOLD_MS <= keyboard.now)
                    }
                    WorkflowMoves::Press => false,
                }
        });
        let Some(way) = over else {
            break;
        };
        state = way.to.unwrap_or(0);
    }
    state
}

/// Whether the keys down let a person do what `transition` is about: a key
/// goes down that is up, goes up that is down, and is held that is down, one
/// of `loose`, those [`maybe_up`], only before its hold time has passed.
fn can_be_done(
    transition: &WorkflowTransition,
    keyboard: &Keyboard,
    loose: &[(String, bool)],
) -> bool {
    let mut down = keyboard.down.iter();
    let keys = &transition.keys;
    match transition.on {
        WorkflowMoves::Press if keys == OTHER_KEY => true,
        WorkflowMoves::Press => !down.any(|down| main_key(&down.combo) == main_key(keys)),
        WorkflowMoves::Release => down.any(|down| down.combo == *keys),
        WorkflowMoves::Time => {
            let was_held = loose.iter().any(|(combo, held)| *held && combo == keys);
            !was_held && down.any(|down| down.combo == *keys)
        }
    }
}

/// A state of the picture come to, with its keys [`maybe_up`].
type Arrival = (u32, Vec<(String, bool)>);

/// The states of the arrivals `at` a recording runs in that nothing shown there
/// or further on ends: `ways`, where each leads.
fn never_ending(
    at: &BTreeMap<Arrival, Keyboard>,
    ways: &BTreeMap<Arrival, BTreeSet<Arrival>>,
) -> BTreeSet<u32> {
    let runs = |arrival: &Arrival| at[arrival].phase().0;
    let mut ends: BTreeSet<&Arrival> = at.keys().filter(|arrival| !runs(arrival)).collect();
    loop {
        let before = ends.len();
        for (from, to) in ways {
            if to.iter().any(|to| ends.contains(to)) {
                ends.insert(from);
            }
        }
        if ends.len() == before {
            break;
        }
    }
    let never = at.keys().filter(|arrival| !ends.contains(arrival));
    never.map(|(state, _)| *state).collect()
}

/// Settings with what the app and the page make of them, worked out once for
/// whatever looks at them: a workflow of many keys takes long to work out.
pub(super) struct Shown {
    /// The keyboard at rest, with the workflow and the shortcuts registered.
    pub(super) start: Keyboard,
    pub(super) view: WorkflowView,
}

impl Shown {
    pub(super) fn of(
        settings: &AppSettings,
        platform: KeyPlatform,
        library: KeyboardImplementation,
    ) -> Self {
        Self::by(Keyboard::new(settings, platform, library))
    }

    /// What the page shows beside the keyboard `start`.
    pub(super) fn by(start: Keyboard) -> Self {
        let by_rules = start.desk.is_some();
        let view = worked_out(by_rules, || {
            let (settings, on) = (&start.settings, start.platform);
            view_by(settings, &Scope::Defaults, on, false, by_rules)
        });
        Self {
            view: view.expect("the page shows it"),
            start,
        }
    }
}

/// Plays every box of the picture of `settings`, and beside them every key
/// of `keys` the picture shows nothing for. In a state with a place for a
/// missing release each of them with that key down and, once let go of there,
/// which changes nothing, with it up.
pub(super) fn played(
    settings: &AppSettings,
    keys: &BTreeSet<String>,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Played {
    played_in(&Shown::of(settings, platform, library), keys)
}

/// [`played`] with what the settings make worked out before.
pub(super) fn played_in(shown: &Shown, keys: &BTreeSet<String>) -> Played {
    let Shown { start, view } = shown;
    let WorkflowView {
        diagram,
        unregistered,
        unreached_states,
        unreached_transitions,
        not_running,
        ..
    } = view;
    let grey = |transition: &WorkflowTransition| {
        transition.on == WorkflowMoves::Press
            && transition
                .exit
                .as_ref()
                .is_some_and(|exit| unregistered.contains(exit))
    };
    let mut out = Played::default();
    let mut by_state = led_to_by_commands(start, diagram);
    by_state.insert(0, start.clone());
    let arrivals = by_state.into_iter().map(|(state, keyboard)| {
        let loose = maybe_up(&keyboard, diagram, state);
        ((state, loose), keyboard)
    });
    let mut arrivals: BTreeMap<Arrival, Keyboard> = arrivals.collect();
    let mut queue: VecDeque<Arrival> = arrivals.keys().cloned().collect();
    let mut ways: BTreeMap<Arrival, BTreeSet<Arrival>> = BTreeMap::new();
    let mut done: BTreeSet<usize> = BTreeSet::new();
    let mut not_come_to: BTreeSet<u32> = BTreeSet::new();
    while let Some(arrival) = queue.pop_front() {
        let mut here = arrivals[&arrival].clone();
        let (state, loose) = &arrival;
        let state = *state;
        // A key still down that a circle without a recording doesn't wait
        // for isn't drawn there.
        let drawn = &diagram.states[state as usize];
        if start.states.contains_key(&drawn.circle) {
            let down: Vec<String> = here.down.iter().map(|down| down.combo.clone()).collect();
            let is_loose = |combo: &String| loose.iter().any(|(keys, _)| keys == combo);
            for combo in down
                .iter()
                .filter(|combo| !drawn.held.contains(combo) && !is_loose(combo))
            {
                here.release(combo);
            }
        }
        let mut leads_on = |to: u32, keyboard: Keyboard| {
            let to = gone_on(diagram, to, &keyboard);
            let next = (to, maybe_up(&keyboard, diagram, to));
            ways.entry(arrival.clone())
                .or_default()
                .insert(next.clone());
            if let std::collections::btree_map::Entry::Vacant(entry) = arrivals.entry(next) {
                queue.push_back(entry.key().clone());
                entry.insert(keyboard);
            }
        };
        for (combo, _) in loose
            .iter()
            .filter(|(combo, _)| no_release(&here, diagram, state, combo))
        {
            let mut keyboard = here.clone();
            keyboard.did.clear();
            keyboard.release(combo);
            if !keyboard.did.is_empty() || keyboard.phase() != here.phase() {
                out.wrong.push(format!(
                    "circle {} with {:?} down: the release of {combo} is missing, but did {:?} \
                     and it is {:?}",
                    drawn.circle,
                    drawn.held,
                    keyboard.did,
                    keyboard.phase()
                ));
                continue;
            }
            leads_on(state, keyboard);
        }
        let from_here: Vec<(usize, &WorkflowTransition)> = diagram
            .transitions
            .iter()
            .enumerate()
            .filter(|(_, transition)| transition.from == state)
            .collect();
        let any_other = from_here
            .iter()
            .map(|(_, transition)| *transition)
            .find(|transition| {
                transition.on == WorkflowMoves::Press && transition.keys == OTHER_KEY
            });
        for (index, transition) in &from_here {
            if !can_be_done(transition, &here, loose) {
                continue;
            }
            done.insert(*index);
            let name = named(diagram, transition);
            let mut keyboard = here.clone();
            keyboard.did.clear();
            keyboard.reached.clear();
            keyboard.play(transition);
            out.boxes += 1;
            if grey(transition) {
                out.grey += 1;
                // Grey: DanyWhere doesn't hear it. A key held back goes to
                // the app in front, as at any other key.
                let did = any_other.map_or(Vec::new(), |other| says(other, &start.kept));
                if keyboard.did != did || !keyboard.reached.contains(&transition.keys) {
                    out.wrong.push(format!(
                        "{name} is grey, but did {:?}, reached the app in front: {:?}",
                        keyboard.did, keyboard.reached
                    ));
                }
                continue;
            }
            let does = says(transition, &start.kept);
            let leads = leads_to(transition, here.phase());
            let passes_on = transition
                .steps
                .iter()
                .any(|step| step.action == "pass_key" && step.key.as_deref() == Some(OTHER_KEY));
            let passed_on = keyboard.reached.iter().any(|key| key == ANOTHER_KEY);
            if tapped_before_it(&here, &keyboard, transition, &does) {
                out.tapped_before.push(name);
                not_come_to.insert(transition.to.unwrap_or(0));
                continue;
            }
            if keyboard.did != does || keyboard.phase() != leads || passes_on && !passed_on {
                out.wrong.push(format!(
                    "{name} says {does:?} and a recording {leads:?}, but did {:?} and it is {:?}, \
                     at {} with {:?}",
                    keyboard.did,
                    keyboard.phase(),
                    keyboard.now,
                    here.down
                        .iter()
                        .map(|down| (&down.combo, down.since))
                        .collect::<Vec<_>>(),
                ));
                continue;
            }
            leads_on(transition.to.unwrap_or(0), keyboard);
        }
        if any_other.is_some() {
            continue;
        }
        for combo in keys {
            let drawn = from_here
                .iter()
                .any(|(_, one)| one.on == WorkflowMoves::Press && one.keys == *combo);
            let main_key_down = here
                .down
                .iter()
                .any(|down| main_key(&down.combo) == main_key(combo));
            // Where only a key's release is waited for, the next start begins
            // beside it.
            let waits = !here.phase().1
                && from_here
                    .iter()
                    .all(|(_, one)| one.on != WorkflowMoves::Press);
            if drawn || main_key_down || waits {
                continue;
            }
            // A key drawn somewhere else is registered there, and here too
            // while the same shortcuts are: it does nothing here.
            let elsewhere = diagram.transitions.iter().any(|one| {
                one.on == WorkflowMoves::Press
                    && one.keys == *combo
                    && !grey(one)
                    && (one.from == 0 || here.phase().1)
            });
            for long in [false, true] {
                let mut keyboard = here.clone();
                keyboard.did.clear();
                keyboard.reached.clear();
                keyboard.press(combo);
                if long {
                    keyboard.until(keyboard.now + HOLD_MS + APART);
                }
                keyboard.release(combo);
                let reached = keyboard.reached.contains(combo);
                let held_back = keyboard.did.is_empty() && !reached;
                if held_back
                    && !elsewhere
                    && here.phase().1
                    && only_after_a_command(&start.kept, diagram, combo)
                {
                    out.after_a_command.insert(combo.clone());
                    continue;
                }
                if !keyboard.did.is_empty() && keyboard.did != ["pass_key"]
                    || (!reached && !elsewhere)
                {
                    let circle = diagram.states[state as usize].circle;
                    let how = if long { "held" } else { "tapped" };
                    out.wrong.push(format!(
                        "circle {circle} with {:?} down: {combo} {how} isn't drawn, but {:?} heard \
                         it, did {:?}, reached the app in front: {:?}",
                        diagram.states[state as usize].held,
                        here.hears(combo).map(|binding| binding.id),
                        keyboard.did,
                        keyboard.reached
                    ));
                }
            }
        }
    }
    let reached: BTreeSet<u32> = arrivals.keys().map(|(state, _)| *state).collect();
    // A key drawn as up is up: a box of a key still down has a place for the
    // release that comes first.
    for (index, transition) in diagram.transitions.iter().enumerate() {
        if reached.contains(&transition.from) && !done.contains(&index) {
            let name = named(diagram, transition);
            out.wrong.push(format!(
                "{name} can't be done, whatever is done there before"
            ));
        }
    }
    // That a box doesn't run, or that a key isn't heard here.
    let warned = !not_running.is_empty() || !unregistered.is_empty();
    for state in never_ending(&arrivals, &ways) {
        if !warned {
            let WorkflowState { circle, held, .. } = &diagram.states[state as usize];
            out.wrong.push(format!(
                "circle {circle} with {held:?} down: nothing shown ends its recording, and the \
                 page doesn't say so"
            ));
        }
    }
    // Where every key is heard, a box nothing leads to says that it never
    // happens; a circle has no such words, its boxes do.
    let never = |transition: &WorkflowTransition| {
        let from = &diagram.states[transition.from as usize];
        not_running.iter().any(|one| {
            Some(&one.id) == transition.exit.as_ref()
                && (one.state, &one.down) == (from.circle, &from.held)
                && one.lacks == [Lacks::NeverHappens]
        })
    };
    let says_so = |state: u32| {
        let mut ways = diagram.transitions.iter();
        ways.any(|way| way.from == state && never(way))
    };
    // What no key leads to is grey, circles and boxes, and nothing else. Not a
    // state that waits for a release before rest and that a command from
    // outside leads to while the key is down: none of the keys played gives one.
    // Nor one that only a box [`tapped_before_it`] leads to.
    let mut by_command = waiting_after_commands(&start.kept.made.workflow, diagram);
    by_command.extend(led_on_from(not_come_to, diagram));
    let unsure = |state: &u32| by_command.contains(state) && !reached.contains(state);
    for index in (0..diagram.states.len() as u32).filter(|index| !unsure(index)) {
        let out_of_reach = unreached_states.contains(&index) || says_so(index);
        if reached.contains(&index) == out_of_reach {
            let state = &diagram.states[index as usize];
            out.wrong.push(format!(
                "circle {} with {:?} down is {}, but {} grey",
                state.circle,
                state.held,
                if reached.contains(&index) {
                    "reached"
                } else {
                    "not reached"
                },
                if unreached_states.contains(&index) {
                    "is"
                } else {
                    "isn't"
                },
            ));
        }
    }
    for (transition, index) in diagram.transitions.iter().zip(0u32..) {
        let works = reached.contains(&transition.from) && !grey(transition);
        let grey = unreached_transitions.contains(&index) || never(transition);
        if !unsure(&transition.from) && works == grey {
            out.wrong.push(format!(
                "{} {}, but {} grey",
                named(diagram, transition),
                if works { "works" } else { "does nothing" },
                if works { "is" } else { "isn't" },
            ));
        }
        out.out_of_reach += usize::from(!reached.contains(&transition.from));
    }
    out
}

/// The states of `diagram` that only wait for keys to go up before rest and
/// that a command from outside leads to, or one of these.
fn waiting_after_commands(workflow: &Workflow, diagram: &WorkflowDiagram) -> BTreeSet<u32> {
    let waits = crate::workflow::complete::changing::waits(workflow);
    let commands = workflow.exits.iter().filter(|exit| exit.on == On::Command);
    let led: BTreeSet<u32> = commands.map(|exit| exit.to).collect();
    let states = (0u32..).zip(&diagram.states);
    let waiting = states.filter(|(_, state)| waits.contains(&state.circle));
    let found = waiting.filter(|(_, state)| led.contains(&state.circle));
    led_on_from(found.map(|(index, _)| index).collect(), diagram)
}

/// The states `found` and all that boxes of `diagram` lead to from there.
fn led_on_from(mut found: BTreeSet<u32>, diagram: &WorkflowDiagram) -> BTreeSet<u32> {
    loop {
        let ways = diagram.transitions.iter();
        let on = ways.filter(|way| found.contains(&way.from));
        let further: Vec<u32> = on.filter_map(|way| way.to).collect();
        let before = found.len();
        found.extend(further);
        if found.len() == before {
            return found;
        }
    }
}

pub(super) fn end(id: &str, shortcut: &str) -> EndKey {
    EndKey {
        id: id.to_string(),
        name: String::new(),
        shortcut: shortcut.to_string(),
        append_text: String::new(),
        send_context: false,
        post_processes: false,
        prompt_id: String::new(),
        send_collected_context: false,
    }
}

pub(super) fn start(id: &str, shortcut: &str) -> StartKey {
    StartKey {
        id: id.to_string(),
        shortcut: shortcut.to_string(),
    }
}

/// The settings as stored on `platform`, each layer with its workflow.
pub(super) fn stored_on(platform: KeyPlatform, library: KeyboardImplementation) -> AppSettings {
    let mut settings = crate::settings::get_default_settings_for(&facts(platform));
    settings.keyboard_implementation = library;
    settings.hold_threshold_ms = HOLD_MS;
    settings
}

pub(super) fn settled(mut settings: AppSettings, platform: KeyPlatform) -> AppSettings {
    settings.default_values = Some(ProfileValues::from_settings(&settings));
    crate::profiles::ensure_profiles(&mut settings);
    stored::settle(&mut settings, platform, None);
    settings
}

/// The case of lists where a hold shortcut's combination ends a recording too.
const HOLD_THAT_ENDS: &str = "a hold shortcut that ends too";

/// What the tests take down: the factory's keys, each template, and lists
/// where a hold shortcut's combination ends a recording too.
fn cases(platform: KeyPlatform, library: KeyboardImplementation) -> Vec<(String, AppSettings)> {
    let factory = settled(stored_on(platform, library), platform);
    let mut cases = vec![("the factory's keys".to_string(), factory.clone())];
    for template in Template::ALL {
        let mut settings = factory.clone();
        let applied = stored::apply_template(&mut settings, DEFAULT_PROFILE_ID, template, platform);
        let here = crate::settings::system_platform();
        if applied.is_err() && here == KeyPlatform::Linux && platform != here {
            // [`systems_changed_here`]
            continue;
        }
        applied.expect("the template applies");
        stored::settle(&mut settings, platform, None);
        cases.push((format!("{template:?}"), settings));
    }
    let mut lists = stored_on(platform, library);
    lists.start_keys = vec![start("start", "ctrl+space")];
    lists.hold_keys = vec![
        end("x", "ctrl+x"),
        end("m", "ctrl+m"),
        end("shift_m", "ctrl+shift+m"),
        end("alt_m", "ctrl+alt+m"),
    ];
    lists.end_keys = vec![
        end("press", "ctrl+space"),
        end("end_shift_m", "ctrl+shift+m"),
        end("enter", "return"),
    ];
    cases.push((HOLD_THAT_ENDS.to_string(), settled(lists, platform)));
    if platform == KeyPlatform::Macos {
        let mut typed = stored_on(platform, library);
        typed.start_keys = vec![start("start", "ctrl+space")];
        typed.hold_keys = vec![end("x", "x"), end("m", "m"), end("shift_m", "shift+m")];
        typed.end_keys = vec![end("press", "ctrl+space"), end("end_shift_m", "shift+m")];
        cases.push(("typed keys that hold".to_string(), settled(typed, platform)));
    }
    cases
}

/// The keys of the boxes at rest, each with its exit.
pub(super) fn boxes_at_rest(
    settings: &AppSettings,
    platform: KeyPlatform,
) -> Vec<(String, String)> {
    let library = settings.keyboard_implementation;
    workflow_for(rules_decide(), settings, platform, library)
        .made
        .workflow
        .exits_from(REST)
        .filter(|exit| exit.on == On::Press)
        .map(|exit| (exit.id.clone(), exit.keys.clone().unwrap_or_default()))
        .collect()
}

/// `settings` with the box `exit` removed on the page.
pub(super) fn without_box(
    settings: &AppSettings,
    exit: &str,
    platform: KeyPlatform,
) -> AppSettings {
    let mut settings = settings.clone();
    let edit = Edit::RemoveExit {
        exit: exit.to_string(),
    };
    stored::edit_layer(&mut settings, DEFAULT_PROFILE_ID, &edit, platform)
        .expect("the page takes the box away");
    stored::settle(&mut settings, platform, None);
    settings
}

/// Every key the lists of `settings` name.
fn keys_of_the_lists(settings: &AppSettings, platform: KeyPlatform) -> BTreeSet<String> {
    let library = settings.keyboard_implementation;
    let kept = workflow_for(rules_decide(), settings, platform, library);
    kept.made
        .workflow
        .exits
        .iter()
        .filter(|exit| exit.on == On::Press && exit.keys.as_deref() != Some(OTHER_KEY))
        .filter_map(|exit| exit.keys.clone())
        .collect()
}

/// One step of taking the boxes at rest of a case down.
struct Step {
    name: String,
    /// How many boxes are gone.
    gone: usize,
    settings: AppSettings,
    /// Every key the lists name.
    keys: BTreeSet<String>,
    platform: KeyPlatform,
}

/// The systems whose workflows these tests change here. A change's lists are
/// checked with the rules of the system the tests run on, and Linux has one
/// the others haven't (`instruction_keys::check_instruction_keys_on`): there
/// only its own workflows can be changed, elsewhere those of every system. All
/// of them on Linux too with `DANYWHERE_EVERY_SYSTEM` set, but for the templates
/// ([`cases`]), which that rule turns down there.
pub(super) fn systems_changed_here() -> Vec<KeyPlatform> {
    match crate::settings::system_platform() {
        KeyPlatform::Linux if std::env::var_os("DANYWHERE_EVERY_SYSTEM").is_none() => {
            vec![KeyPlatform::Linux]
        }
        _ => SYSTEMS.to_vec(),
    }
}

/// Every step of taking the boxes at rest of every case down until none is
/// left, the first box first and the last box first; made once for the
/// tests that go through them.
fn all_steps() -> &'static [Step] {
    static STEPS: OnceLock<Vec<Step>> = OnceLock::new();
    STEPS.get_or_init(|| {
        let machines = systems_changed_here()
            .into_iter()
            .flat_map(|system| LIBRARIES.map(|library| (system, library)));
        std::thread::scope(|scope| {
            let running: Vec<_> = machines
                .map(|(platform, library)| scope.spawn(move || steps_on(platform, library)))
                .collect();
            running
                .into_iter()
                .flat_map(|steps| steps.join().expect("the steps"))
                .collect()
        })
    })
}

fn steps_on(platform: KeyPlatform, library: KeyboardImplementation) -> Vec<Step> {
    let mut steps = Vec::new();
    for (case, whole) in cases(platform, library) {
        let keys = keys_of_the_lists(&whole, platform);
        for order in ["first", "last"] {
            let mut settings = whole.clone();
            for gone in 0.. {
                steps.push(Step {
                    name: format!(
                        "{case} on {} with {}, the {order} box first",
                        system_name(platform),
                        library_name(library)
                    ),
                    gone,
                    settings: settings.clone(),
                    keys: keys.clone(),
                    platform,
                });
                let boxes = boxes_at_rest(&settings, platform);
                let next = match order {
                    "first" => boxes.first(),
                    _ => boxes.last(),
                };
                let Some((exit, _)) = next else {
                    break;
                };
                settings = without_box(&settings, exit, platform);
            }
        }
    }
    steps
}

/// Goes through [`all_steps`].
fn steps_down(mut each: impl FnMut(&str, usize, &AppSettings, &BTreeSet<String>, KeyPlatform)) {
    for step in all_steps() {
        each(
            &step.name,
            step.gone,
            &step.settings,
            &step.keys,
            step.platform,
        );
    }
}

/// Counts what is wrong, says the first of it, and fails if anything is.
pub(super) fn none_wrong(what: &str, steps: usize, wrong: &[String]) {
    eprintln!("{what}: {} of {steps} steps wrong", wrong.len());
    for one in wrong.iter().take(12) {
        eprintln!("  {one}");
    }
    assert!(wrong.is_empty(), "{what}: {} wrong", wrong.len());
}

/// At rest exactly the keys of the boxes at rest are registered, after the
/// last one none, so every other key reaches the app in front, held too.
#[test]
fn a_box_taken_down_at_rest_lets_go_of_its_key() {
    let (mut steps, mut wrong) = (0, Vec::new());
    steps_down(|name, gone, settings, _, platform| {
        steps += 1;
        let library = settings.keyboard_implementation;
        let kept = workflow_for(rules_decide(), settings, platform, library);
        let registered: BTreeSet<String> = registered(settings, &kept, platform, library, false)
            .into_iter()
            .map(|binding| binding.current_binding.to_lowercase())
            .collect();
        let unheard: BTreeSet<String> = worked_out(rules_decide(), || {
            view(settings, &Scope::Defaults, platform, false)
        })
        .unwrap()
        .unregistered
        .into_iter()
        .collect();
        let boxes: BTreeSet<String> = boxes_at_rest(settings, platform)
            .into_iter()
            .filter(|(exit, _)| !unheard.contains(exit))
            .map(|(_, keys)| keys.to_lowercase())
            .collect();
        if registered != boxes {
            wrong.push(format!(
                "{name}, {gone} gone: registered {registered:?}, the boxes {boxes:?}"
            ));
        }
    });
    none_wrong("registered at rest beside the boxes there", steps, &wrong);
}

/// A hold shortcut whose combination is an end shortcut's too, its box at
/// rest taken down: during a recording the combination is registered as
/// the end shortcut, ends the recording by it once, and its release does
/// nothing. On Linux, which registers nothing during a recording, the box
/// is grey.
#[test]
fn an_end_shortcut_on_a_key_taken_down_at_rest_ends_by_itself() {
    let (mut steps, mut wrong) = (0, Vec::new());
    for platform in systems_changed_here() {
        for library in LIBRARIES {
            for (case, whole) in cases(platform, library) {
                let Some(shared) = whole
                    .end_keys
                    .iter()
                    .find(|end| end.id == "end_shift_m")
                    .map(|end| end.shortcut.clone())
                else {
                    continue;
                };
                let name = format!(
                    "{case} on {} with {}",
                    system_name(platform),
                    library_name(library)
                );
                let boxes = boxes_at_rest(&whole, platform);
                let (exit, _) = boxes.iter().find(|(_, keys)| *keys == shared).unwrap();
                let settings = without_box(&whole, exit, platform);
                steps += 1;
                let mut keyboard = Keyboard::new(&settings, platform, library);
                keyboard.press("ctrl+space");
                keyboard.release("ctrl+space");
                keyboard.did.clear();
                let binding = keyboard.hears(&shared).map(|binding| binding.id);
                keyboard.press(&shared);
                keyboard.release(&shared);
                let expected = (platform != KeyPlatform::Linux)
                    .then(|| crate::end_keys::binding_id("end_shift_m"));
                let ends: Vec<String> = expected
                    .iter()
                    .map(|_| {
                        let end = EndChoice::Key("end_shift_m".to_string());
                        format!("stop_recording as {end:?}")
                    })
                    .collect();
                if binding != expected || keyboard.did != ends {
                    wrong.push(format!(
                        "{name}: {shared} comes under {binding:?} and did {:?}",
                        keyboard.did
                    ));
                }
            }
        }
    }
    none_wrong("an end shortcut on a key taken down", steps, &wrong);
}

/// Every box the picture draws as heard is registered in its circle, every
/// grey one isn't: at rest and in a secret recording what is registered all
/// along, in a recording that shows its own keys besides.
#[test]
fn the_picture_and_the_registration_say_the_same() {
    let (mut steps, mut wrong) = (0, Vec::new());
    let (mut boxes, mut differ) = (0, 0);
    steps_down(|name, gone, settings, _, platform| {
        steps += 1;
        let library = settings.keyboard_implementation;
        let kept = workflow_for(rules_decide(), settings, platform, library);
        let on = |recording| registered(settings, &kept, platform, library, recording);
        let (at_rest, recording) = (on(false), on(true));
        let unheard = worked_out(rules_decide(), || {
            view(settings, &Scope::Defaults, platform, false)
        })
        .unwrap()
        .unregistered;
        let phases = crate::workflow::phases_of(&kept.made.workflow);
        let mut here = Vec::new();
        for exit in &kept.made.workflow.exits {
            let Some(keys) = exit.keys.as_deref().filter(|keys| *keys != OTHER_KEY) else {
                continue;
            };
            let Some(phase) = phases.get(&exit.from).filter(|_| exit.on == On::Press) else {
                continue;
            };
            boxes += 1;
            let bindings = match phase {
                crate::workflow::Phase::Idle | crate::workflow::Phase::Secret => &at_rest,
                _ => &recording,
            };
            let heard = bindings
                .iter()
                .any(|one| crate::key_sides::identical_press(&one.current_binding, keys));
            // A press that changes nothing isn't drawn.
            let drawn = !exit.steps.is_empty() || exit.to != exit.from;
            if drawn && heard == unheard.contains(&exit.id) {
                differ += 1;
                here.push(format!("{keys} in circle {}", exit.from));
            }
        }
        if !here.is_empty() {
            wrong.push(format!("{name}, {gone} gone: {here:?}"));
        }
    });
    eprintln!("{differ} of {boxes} presses differ");
    none_wrong("the picture beside the registration", steps, &wrong);
}

/// The keys pressed after every step: what the picture shows happens, and
/// nothing else.
#[test]
fn the_keys_do_what_the_picture_shows_while_the_boxes_at_rest_are_taken_down() {
    let (mut steps, mut wrong) = (0, Vec::new());
    let mut sums = Played::default();
    let mut known = BTreeSet::new();
    let mut tapped_before = 0;
    steps_down(|name, gone, settings, keys, platform| {
        steps += 1;
        let played = played(settings, keys, platform, settings.keyboard_implementation);
        tapped_before += played.tapped_before.len();
        sums.boxes += played.boxes;
        sums.grey += played.grey;
        sums.out_of_reach += played.out_of_reach;
        for combo in played.after_a_command {
            let on = format!(" on {} with ", system_name(platform));
            let (case, rest) = name.split_once(&on).expect("the case's name");
            let (_, order) = rest.split_once(", ").expect("the order");
            known.insert(format!("{case}, {order}, {gone} gone: {combo}"));
        }
        if !played.wrong.is_empty() {
            let count = played.wrong.len();
            sums.wrong.extend(played.wrong.iter().cloned());
            wrong.push(format!(
                "{name}, {gone} gone: {count} wrong, first: {:?}",
                &played.wrong[..count.min(3)]
            ));
        }
    });
    eprintln!(
        "{} boxes played, {} grey, {} out of reach, {tapped_before} after a tap, {} differences",
        sums.boxes,
        sums.grey,
        sums.out_of_reach,
        sums.wrong.len()
    );
    none_wrong("the keys beside the picture", steps, &wrong);
    let known: Vec<&str> = known.iter().map(String::as_str).collect();
    let expected: &[&str] = match crate::settings::system_platform() {
        KeyPlatform::Linux => &[],
        _ => &HELD_BACK_AFTER_A_COMMAND,
    };
    assert_eq!(known, expected);
}

/// What the picture shows for [`tapped_before_it`]: a start that has a box
/// beside a key held back begins there without one at rest too.
#[test]
#[ignore = "handy-keys says that the key held back was a tap before the press comes"]
fn a_start_beside_a_key_held_back_needs_no_box_at_rest() {
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let mut all = cases(platform, library).into_iter();
    let (_, whole) = all.find(|(case, _)| case == HOLD_THAT_ENDS).unwrap();
    let boxes = boxes_at_rest(&whole, platform);
    let (exit, _) = boxes.iter().find(|(_, keys)| keys == "ctrl+m").unwrap();
    let settings = without_box(&whole, exit, platform);
    let mut keyboard = Keyboard::new(&settings, platform, library);
    keyboard.press("ctrl+x");
    assert_eq!(keyboard.did, ["start_secret"]);
    keyboard.did.clear();
    keyboard.press("ctrl+m");
    let does = ["discard_recording", "pass_key", "start_secret"];
    assert_eq!(keyboard.did, does);
    assert_eq!(keyboard.phase(), (true, false));
}

/// A start shortcut in lists without an end shortcut, which no page stores
/// (`end_keys::still_ends`): no key would end its recording, so it stays with
/// the app in front and its box says what is missing. A hold shortcut ends its
/// own, and a command from outside starts and ends one.
#[test]
fn a_start_that_no_key_ends_stays_with_the_app_in_front() {
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let what = format!("{platform:?} {library:?}");
            let mut lists = stored_on(platform, library);
            lists.start_keys = vec![start("start", "ctrl+space")];
            lists.hold_keys = vec![end("x", "ctrl+x")];
            lists.end_keys = Vec::new();
            lists.instruction_keys = Vec::new();
            let shown = Shown::of(&settled(lists, platform), platform, library);
            let mut not_running = shown.view.not_running.iter();
            assert!(
                not_running.any(|one| one.state == REST
                    && one.down.is_empty()
                    && matches!(one.lacks[..], [Lacks::EndOfRecording { .. }])),
                "{what}: {:?}",
                shown.view.not_running
            );
            let mut keyboard = shown.start.clone();
            keyboard.press("ctrl+space");
            keyboard.release("ctrl+space");
            assert!(!keyboard.phase().0, "{what}: nothing starts");
            keyboard.press("ctrl+x");
            keyboard.until(keyboard.now + HOLD_MS + 100);
            assert!(keyboard.phase().0, "{what}: the hold shortcut starts");
            keyboard.release("ctrl+x");
            assert!(!keyboard.phase().0, "{what}: and ends it");
            for records in [true, false] {
                keyboard.command(crate::workflow::TOGGLE);
                assert_eq!(keyboard.phase().0, records, "{what}: the command");
            }
        }
    }
}

/// A workflow nobody changed, made of lists at random: at rest every start
/// and hold shortcut of the lists is registered, as before there was a
/// picture to change, but for a start shortcut that no key ends; and what is
/// registered besides during a recording and what the picture draws grey are
/// what the workflow says by itself.
#[test]
fn a_workflow_nobody_changed_registers_all_of_its_lists() {
    use crate::workflow::registration::{
        heard, recording_bindings, recording_bindings_of, registers,
    };
    use crate::workflow::tests::random_lists::{random_values, Numbers};
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let mut numbers = Numbers(0x5eed_2026_1224);
            let stored = stored_on(platform, library);
            let base = ProfileValues::from_settings(&stored);
            for round in 0..40 {
                let mut settings = stored.clone();
                random_values(&mut numbers, &base).apply_to(&mut settings);
                let settings = settled(settings, platform);
                let kept = workflow_for(rules_decide(), &settings, platform, library);
                let what = format!("{platform:?} {library:?}, lists {round}");
                let starting = crate::start_keys::bindings_to_register(
                    &settings.start_keys,
                    &settings.hold_keys,
                );
                let at_rest = registered_now(
                    starting.clone(),
                    &settings,
                    false,
                    REST,
                    platform,
                    library,
                    &kept,
                );
                let ends = !settings.end_keys.is_empty();
                let holds = |id: &str| settings.hold_keys.iter().any(|hold| id.ends_with(&hold.id));
                let starting: BTreeMap<String, ShortcutBinding> = starting
                    .into_iter()
                    .filter(|binding| ends || holds(&binding.id))
                    .map(|binding| (binding.id.clone(), binding))
                    .collect();
                assert_eq!(at_rest, starting, "{what}: at rest");
                assert_eq!(
                    recording_bindings_of(&kept.values, &kept.made, platform, library),
                    recording_bindings(&kept.values, &kept.made.workflow, platform, library),
                    "{what}: during a recording"
                );
                let heard = heard(&kept.values, &kept.made, platform, library);
                for exit in kept.made.workflow.exits.iter().filter(|exit| {
                    // A press that changes nothing isn't drawn.
                    exit.on == On::Press
                        && exit.keys.as_deref() != Some(OTHER_KEY)
                        && (!exit.steps.is_empty() || exit.to != exit.from)
                }) {
                    assert_eq!(
                        heard.contains(&exit.id),
                        registers(&kept.made.workflow, exit, platform, library),
                        "{what}: {:?} in circle {}",
                        exit.keys,
                        exit.from
                    );
                }
            }
        }
    }
}

#[path = "workflow_locked_tests.rs"]
mod locked;

#[path = "workflow_own_end_key_tests.rs"]
mod own_end_key;

#[path = "workflow_kept_on_switch_tests.rs"]
mod kept_on_switch;

#[path = "workflow_release_gone_tests.rs"]
mod release_gone;
