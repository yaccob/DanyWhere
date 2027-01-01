//! Today's coordinator as the app drives it, for the comparison with the
//! workflow (`workflow_tests.rs`, `workflow_proof_tests.rs`): the keys
//! registered as `shortcut::profile_sync::desired_through` registers them,
//! on each system with each keyboard library, handy-keys' reports on a
//! tap-through press as handy-keys makes them, Escape as the cancel
//! shortcut registered while a recording shows, the commands from outside
//! as `signal_handle` hands them in, and an end as `actions::stop_transcription`
//! reads it: the dictation's snapshot (`dictation_snapshot::build`, with the
//! spoken instruction where one was recorded), from which [`Outcome`] takes
//! what the dictation does. Nothing of the workflow is asked here: a rule of
//! the workflow that is wrong can't be wrong on this side too.

use std::rc::Rc;

use super::workflow_states::app::worked_out;
use super::*;
use crate::append_text::KeyPlatform;
use crate::end_keys::EndKey;
use crate::key_combo::registration::{key_registration, KeyRegistration};
use crate::profiles::ProfileValues;
use crate::settings::{AppSettings, KeyboardImplementation};
use crate::workflow::TOGGLE_POST_PROCESS;

/// The hold time of every comparison.
pub(super) const HOLD_MS: u64 = 300;

/// The key that stands for any key no list names.
pub(super) const OTHER: &str = "other";

/// A key reported down or up at a time in ms, a command from outside,
/// the application in front changing to one whose profile is the one of
/// that index, Escape pressed, or another key (one no list names) tapped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Key {
    Down(u64, &'static str),
    Up(u64, &'static str),
    Command(u64, &'static str),
    Switch(u64, usize),
    Escape(u64),
    Other(u64),
}

impl Key {
    /// When it happens.
    pub(crate) fn at(&self) -> u64 {
        match *self {
            Key::Down(at, _)
            | Key::Up(at, _)
            | Key::Command(at, _)
            | Key::Switch(at, _)
            | Key::Escape(at)
            | Key::Other(at) => at,
        }
    }
}

/// What a sequence came to, one entry per thing that happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Did {
    Start,
    StartSecret,
    Reveal,
    Instruction,
    Discard,
    /// A key went to the app in front after DanyWhere held it back: the
    /// combination, or [`OTHER`].
    Pass(String),
    /// Escape cancelled the recording.
    Cancel,
    End(Outcome),
}

/// What an end does, with every value that decides something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Outcome {
    /// Post-processing, if the dictation post-processes.
    pub post: Option<Post>,
    /// The text goes into the app in front (else onto the clipboard).
    pub insert: bool,
    /// The text appended.
    pub text: String,
    /// The keys pressed after it, by their names on the system.
    pub keys: Vec<String>,
    /// The text pieces go in with it.
    pub text_pieces: bool,
    /// What becomes of the text pieces that went: "disabled", "removed",
    /// "kept".
    pub text_after: String,
    /// What becomes of the context that went.
    pub context_after: String,
}

/// A post-processing's values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Post {
    /// With the spoken instruction.
    pub instruction: bool,
    /// The end's prompt.
    pub prompt: Option<String>,
    /// Earlier dictations go along as context.
    pub earlier: bool,
    /// The collected context goes along.
    pub context: bool,
}

/// What today's coordinator does that the workflow doesn't, each left out
/// of a run on request, so that a difference counts as explained only
/// where leaving it out makes both alike (`workflow_proof_tests.rs`,
/// `KNOWN`). Reported on the card of the proof (2026-12-17); which side is
/// right is decided there, and neither side is adapted here.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Leave {
    /// A start or hold shortcut that isn't registered on this system with
    /// this library takes no press, so `profile_sync::desired_through`
    /// registers an end or instruction shortcut on its very combination
    /// during a recording; the workflow names the press as the start or
    /// hold shortcut's, which `workflow::registration` doesn't register in
    /// a recording either. Left out: the end or instruction shortcut isn't
    /// registered there.
    pub end_on_unregistered: bool,
    /// A command from outside ends a secret recording while handy-keys
    /// still holds its key back; "a press already held back keeps its
    /// course" (handy-keys' `set_tap_through_paused`), so its tap, or
    /// another key, hands it to the app in front after the end. The
    /// workflow's command hands nothing on. Left out: the held-back press
    /// ends with the command.
    pub key_after_command: bool,
    /// The keyboard library refuses a combination its rule doesn't take
    /// (Tauri's plugin: a side of a modifier, Fn, modifiers alone,
    /// `key_combo::rules::check_for_tauri`), whatever list it is in;
    /// `workflow::registration` takes it as registered. Left out: the
    /// library takes every combination that reads.
    pub library_refuses: bool,
}

impl Leave {
    /// The differences of `mask`, a bit each in the order of the fields.
    pub(super) fn of(mask: u8) -> Self {
        Self {
            end_on_unregistered: mask & 1 != 0,
            key_after_command: mask & 2 != 0,
            library_refuses: mask & 4 != 0,
        }
    }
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
#[derive(Clone)]
struct HeldBack {
    combo: &'static str,
    id: String,
    since: u64,
    held: bool,
}

/// Registrations by their combination.
type Registered = Vec<(String, Binding)>;

/// The registrations of `values` on `platform` with `library`, as
/// `shortcut::profile_sync::desired_through` makes them: the start and hold
/// shortcuts the way registers, all along; during a recording, except on
/// Linux, the ends, then the instruction keys while the profile takes them
/// (`instruction_keys::taken`), then those with each hold shortcut's
/// modifiers, each where no registered start or hold shortcut, the cancel
/// shortcut or an earlier one of them has a combination one press fires
/// with it. The app's own shortcuts (`app_keys::APP_BINDINGS`), which
/// `desired_through` counts as taken too, are left out: `app_keys::migrate`
/// gives none of them a press a start, hold, end or instruction shortcut
/// shares, so they take nothing from these lists.
fn registrations(
    values: &ProfileValues,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    leave: Leave,
) -> (Registered, Registered) {
    if library == KeyboardImplementation::None {
        return (Vec::new(), Vec::new());
    }
    // What the backend registers at all: Tauri's plugin by its rule (a
    // main key, no Fn, its parser), handy-keys what parses
    // (`shortcut::tauri_impl::register_shortcut`, `handy_keys::do_register`).
    let backend_takes = |combo: &str| match library {
        KeyboardImplementation::Tauri if !leave.library_refuses => {
            crate::key_combo::rules::check_for_tauri(combo).is_ok()
        }
        _ => crate::key_combo::rules::check_for_handy_keys(combo).is_ok(),
    };
    // The start and hold shortcuts `desired_through` counts as taking their
    // press: those `key_registration` registers on this way.
    let mut dictation: Vec<String> = Vec::new();
    let mut claimed: Vec<String> = Vec::new();
    let mut always: Registered = Vec::new();
    for binding in crate::start_keys::bindings_to_register(&values.start_keys, &values.hold_keys) {
        let registration =
            key_registration(&binding.id, &binding.current_binding, platform, library);
        if registration.registers() {
            claimed.push(binding.current_binding.clone());
            if backend_takes(&binding.current_binding) {
                always.push((
                    binding.current_binding.clone(),
                    Binding::Dictation(binding.id, registration == KeyRegistration::TapThrough),
                ));
            }
        } else {
            dictation.push(binding.current_binding);
        }
    }
    let mut during: Registered = Vec::new();
    if platform == KeyPlatform::Linux {
        return (always, during);
    }
    let mut wanted: Registered = crate::end_keys::bindings_to_register(&values.end_keys)
        .into_iter()
        .zip(
            values
                .end_keys
                .iter()
                .filter(|end| !end.shortcut.trim().is_empty()),
        )
        .map(|(binding, end)| (binding.current_binding, Binding::End(end.id.clone())))
        .collect();
    let instruction_keys: &[EndKey] = if values.post_process_mode.allows() {
        &values.instruction_keys
    } else {
        &[]
    };
    for key in instruction_keys {
        for binding in crate::instruction_keys::bindings_to_register(std::slice::from_ref(key)) {
            wanted.push((
                binding.current_binding,
                Binding::Instruction(key.id.clone()),
            ));
        }
    }
    for key in instruction_keys {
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
    let cancel = values
        .bindings
        .get("cancel")
        .map(|binding| binding.current_binding.clone());
    // Those it doesn't register: their combinations stay free for an end
    // or instruction shortcut, unless that difference is left out.
    let held_off: &[String] = if leave.end_on_unregistered {
        &dictation
    } else {
        &[]
    };
    // What `desired_through` counts as taken, whether the backend then
    // registers it or not.
    let mut taken: Vec<String> = claimed;
    taken.extend(held_off.iter().cloned());
    taken.extend(cancel);
    for (combo, binding) in wanted {
        if taken
            .iter()
            .any(|taken| crate::key_sides::same_press(taken, &combo))
        {
            continue;
        }
        taken.push(combo.clone());
        // Refused by the backend, it isn't there.
        if backend_takes(&combo) {
            during.push((combo, binding));
        }
    }
    (always, during)
}

/// [`registrations`] as lines, `<combination> <what>`, at rest and during
/// a recording, in their order: what the system has registered then.
pub(super) fn registered_lines(
    values: &ProfileValues,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> (Vec<String>, Vec<String>) {
    let line = |(combo, binding): &(String, Binding)| {
        let what = match binding {
            Binding::Dictation(id, _) => id.clone(),
            Binding::End(id) => crate::end_keys::binding_id(id),
            Binding::Instruction(id) => crate::instruction_keys::binding_id(id),
        };
        format!("{} {what}", combo.trim().to_lowercase())
    };
    let (always, during) = registrations(values, platform, library, Leave::default());
    (
        always.iter().map(line).collect(),
        during.iter().map(line).collect(),
    )
}

/// A key's name as the comparison writes it.
pub(super) fn key_name(combo: &str) -> String {
    combo.trim().to_lowercase()
}

/// The workflow `values` make on `platform` with `library`, as the app
/// keeps it (`workflow::KeptWorkflows`): made once per process, so that the
/// run beside the coordinator ([`super::follow`]) costs no making at a
/// press here either. As the coordinator that decides reads it, not
/// complete, whoever decides by default.
fn kept_of(
    values: &ProfileValues,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> std::sync::Arc<crate::workflow::Kept> {
    use std::collections::HashMap;
    use std::sync::{Arc, LazyLock, Mutex};
    static KEPT: LazyLock<Mutex<HashMap<String, Arc<crate::workflow::Kept>>>> =
        LazyLock::new(Default::default);
    let key = format!(
        "{platform:?} {library:?} {}",
        serde_json::to_string(values).unwrap()
    );
    if let Some(kept) = KEPT.lock().unwrap().get(&key) {
        return kept.clone();
    }
    let kept = worked_out(false, || {
        crate::workflow::make(values, HOLD_MS, platform, library)
    });
    let kept = Arc::new(kept);
    KEPT.lock().unwrap().entry(key).or_insert(kept).clone()
}

/// How a recording can end from where it is ([`Today::ways_to_end`]).
#[derive(Debug)]
pub(super) struct WaysToEnd {
    /// Whether a key holds it.
    pub held: bool,
    /// The end that key's release would make, as asked before it.
    pub asked: Option<EndChoice>,
    /// Each way it can end, and the end that makes, as the coordinator
    /// hands it over.
    pub ends: Vec<(String, EndChoice)>,
}

/// Today's coordinator with the keys of a profile registered, and
/// handy-keys' reports on a tap-through press; cloned, it goes on from
/// where it is, so that sequences that begin alike share their beginning.
#[derive(Clone)]
pub(super) struct Today {
    values: Rc<ProfileValues>,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    leave: Leave,
    state: CoordinatorState,
    t0: Instant,
    /// The start and hold shortcuts, registered all along.
    always: Rc<Registered>,
    /// The ends and instruction keys, registered during a recording.
    during: Rc<Registered>,
    held_back: Option<HeldBack>,
    /// The releases whose grace window runs, until when.
    grace_until: Option<u64>,
    instruction: bool,
    secret: bool,
    /// The profile in use when the recording began, whose keys made the
    /// end ([`in_front`]).
    began: Option<Rc<ProfileValues>>,
    /// The profile whose keys are registered: the one in use, unless a key
    /// that holds the recording means nothing in it
    /// (`app_profiles::HeldKey`).
    keys: Rc<ProfileValues>,
    /// The key that holds the recording (`app_profiles::HeldKey::holds`).
    held: Option<String>,
    /// The instruction key that cut the recording and holds it too
    /// (`app_profiles::HeldKey::instruction_holds`).
    instruction_held: Option<String>,
    /// The phase was a locked recording after the last event.
    locked: bool,
    /// The workflow of [`Self::keys`], which the run beside the coordinator
    /// follows (`EffectRunner::workflow`).
    workflow: std::sync::Arc<crate::workflow::Kept>,
    /// The index of the profile in use among those fed in ([`Self::feed`]),
    /// and of the one whose keys apply, which the run hears of as the
    /// workflow's layer (`EffectRunner::workflow_layer`).
    values_layer: usize,
    keys_layer: usize,
    /// The profile whose keys apply was changed during the recording
    /// ([`Self::change_here`]): its workflow as changed, which the run is
    /// offered and keeps aside until rest, while the shortcuts registered
    /// and the roles of a press stay those of the workflow it kept
    /// (`shortcut::profile_sync::desired_in`,
    /// `shortcut::profile_sync::keys_meant`).
    changed_here: Option<(Rc<ProfileValues>, std::sync::Arc<crate::workflow::Kept>)>,
    did: Vec<Did>,
    /// The last end the coordinator made, as it hands it over.
    last_end: Option<EndChoice>,
    /// A dictation ended stays processed until [`Self::done`]; else it is
    /// processed at once.
    keep_busy: bool,
    /// An end is only noted ([`Self::last_end`]), not worked out: what it
    /// does ([`Self::outcome`]) takes far longer than everything before it.
    only_ends: bool,
}

impl Today {
    /// Today's coordinator at rest with the profile of `values` in use.
    pub(super) fn starting(
        values: ProfileValues,
        platform: KeyPlatform,
        library: KeyboardImplementation,
        leave: Leave,
    ) -> Self {
        let (always, during) = registrations(&values, platform, library, leave);
        Self {
            values: Rc::new(values.clone()),
            platform,
            library,
            leave,
            state: CoordinatorState::new(),
            t0: Instant::now(),
            always: Rc::new(always),
            during: Rc::new(during),
            held_back: None,
            grace_until: None,
            instruction: false,
            secret: false,
            began: None,
            workflow: kept_of(&values, platform, library),
            keys: Rc::new(values),
            values_layer: 0,
            keys_layer: 0,
            changed_here: None,
            held: None,
            instruction_held: None,
            locked: false,
            did: Vec::new(),
            last_end: None,
            keep_busy: false,
            only_ends: false,
        }
    }

    /// Every dictation ended is processed until [`Self::done`], so keys
    /// can come while the pipeline is busy.
    pub(super) fn busy(mut self) -> Self {
        self.keep_busy = true;
        self
    }

    /// Ends are only noted, never worked out: [`Self::did`] names none.
    pub(super) fn only_ends(mut self) -> Self {
        self.only_ends = true;
        self
    }

    /// The dictation being processed is done at `ms`
    /// (`Command::ProcessingFinished`), which may start a press
    /// remembered meanwhile.
    pub(super) fn done(&mut self, ms: u64) {
        self.time_until(ms);
        assert!(
            self.state.stage == Stage::Processing,
            "nothing is processed"
        );
        let next = self.state.on_processing_finished();
        self.took(next);
        self.see_lock();
        self.state.settle_follow();
    }

    /// A cancel handed in at `ms` from anywhere, the tray's too, whatever
    /// the phase (`TranscriptionCoordinator::cancel`).
    pub(super) fn cancel(&mut self, ms: u64) {
        self.time_until(ms);
        let effect = self.state.on_cancel();
        self.took(Some(effect));
        self.see_lock();
        self.state.settle_follow();
    }

    /// What happened so far.
    pub(super) fn did(&self) -> &[Did] {
        &self.did
    }

    /// The profile in use changes to `values` (the application in front
    /// changed): `shortcut::profile_sync` registers its keys, and what becomes
    /// of the text is its to say, whether it has the end's key or not
    /// ([`in_front`]).
    fn switch_to(&mut self, values: ProfileValues, layer: usize) {
        self.values = Rc::new(values);
        self.values_layer = layer;
        self.follow_keys();
    }

    /// The settings of the profile in use change to `values` at `ms` (a
    /// person changed its keys): at rest its keys apply at once; during a
    /// recording of its keys the run keeps the workflow it began with, and
    /// the shortcuts and the roles of a press stay with it until rest
    /// (`workflow::during_recording`).
    pub(super) fn change_here(&mut self, ms: u64, values: ProfileValues) {
        self.time_until(ms);
        let values = Rc::new(values);
        let recording = self.state.follow.followed().is_some();
        self.values = values.clone();
        if recording && self.keys_layer == self.values_layer {
            let changed = kept_of(&values, self.platform, self.library);
            self.changed_here = Some((values, changed));
            return;
        }
        self.follow_keys();
    }

    /// At rest a change of the profile whose keys apply that waited
    /// ([`Self::change_here`]) applies.
    fn rest_takes_the_change(&mut self) {
        if self.changed_here.is_none() || self.state.follow.followed().is_some() {
            return;
        }
        self.changed_here = None;
        self.follow_keys();
    }

    /// `shortcut::profile_sync` registers the keys of the profile in use,
    /// unless the key that holds the recording means nothing there
    /// (`app_profiles::HeldKey::keys_settings`).
    fn follow_keys(&mut self) {
        if self
            .held
            .as_deref()
            .is_some_and(|keys| !crate::end_keys::means_something(&self.values, keys))
            || self.instruction_held.as_deref().is_some_and(|keys| {
                !crate::end_keys::instruction_means_something(&self.values, keys)
            })
        {
            return;
        }
        if Rc::ptr_eq(&self.keys, &self.values) {
            return;
        }
        if self.changed_here.is_some()
            && self.values_layer == self.keys_layer
            && self.state.follow.followed().is_some()
        {
            return;
        }
        // Keys of another profile, or the change's at rest: what waited is
        // the profile's stored state now, which applies when it comes back.
        self.changed_here = None;
        let (always, during) = registrations(&self.values, self.platform, self.library, self.leave);
        self.keys = self.values.clone();
        self.keys_layer = self.values_layer;
        self.workflow = kept_of(&self.keys, self.platform, self.library);
        self.always = Rc::new(always);
        self.during = Rc::new(during);
    }

    /// The recording no longer holds on a key: locked, ended or gone
    /// (`coordinator_effects`, `HeldKey::let_go`).
    fn let_go(&mut self) {
        let instruction = self.instruction_held.take().is_some();
        if self.held.take().is_some() || instruction {
            self.follow_keys();
        }
    }

    /// A recording began on `combo`: where its press holds (a hold
    /// shortcut has its combination), the key holds it
    /// (`coordinator_effects`, `HeldKey::holds`).
    fn holds(&mut self, combo: &str) {
        self.began = Some(self.values.clone());
        let held = crate::app_profiles::HeldKey::default();
        self.held = held
            .holds(combo, (*self.keys).clone())
            .then(|| combo.to_string());
    }

    fn at(&self, ms: u64) -> Instant {
        self.t0 + Duration::from_millis(ms)
    }

    /// What an end with `end` of `binding_id` does: the dictation's
    /// snapshot as `actions::stop_transcription` takes it, in settings
    /// whose post-processing notice was never told (`not_set_up_notice`
    /// decides outside the keys).
    fn outcome(&self, binding_id: &str, end: &EndChoice) -> Outcome {
        // A release is said in the ids of the profile the recording began in, a
        // press in those of the profile whose keys are registered.
        let read = match end.is_a_press() {
            true => &self.keys,
            false => self.began.as_ref().unwrap_or(&self.values),
        };
        let end = in_front(read, &self.values, end);
        outcome_in(
            &self.values,
            self.platform,
            binding_id,
            &end,
            self.instruction,
        )
    }

    fn took(&mut self, effect: Option<Effect>) {
        let Some(effect) = effect else {
            return;
        };
        self.state.follow.saw(&effect);
        match effect {
            Effect::Start {
                binding_id,
                hotkey_string,
            } => {
                self.holds(&hotkey_string);
                self.state.on_start_result(&binding_id, true);
                self.did.push(Did::Start);
            }
            Effect::StartInstruction { binding_id, .. } => {
                panic!("the lists start no instruction at rest: {binding_id}")
            }
            Effect::StartSecret { hotkey_string, .. } => {
                self.holds(&hotkey_string);
                self.secret = true;
                self.did.push(Did::StartSecret);
            }
            Effect::Reveal { .. } => {
                self.secret = false;
                self.did.push(Did::Reveal);
            }
            Effect::DiscardSecret { .. } => {
                self.secret = false;
                self.let_go();
                self.did.push(Did::Discard);
            }
            Effect::BeginInstruction { .. } => {
                self.state.on_instruction_result(true);
                self.instruction = true;
                // The app's runner: an instruction key of the profile whose
                // keys apply holds the recording (`coordinator_effects`).
                if let Some(id) = self.state.instruction_key_holding() {
                    let held = crate::app_profiles::HeldKey::default();
                    if held.instruction_holds(&id, (*self.keys).clone()) {
                        self.began.get_or_insert_with(|| self.keys.clone());
                        self.instruction_held = self
                            .keys
                            .instruction_keys
                            .iter()
                            .find(|key| key.id == id)
                            .map(|key| key.shortcut.clone());
                    }
                }
                self.did.push(Did::Instruction);
            }
            Effect::Discard { .. } => {
                self.instruction = false;
                self.let_go();
                self.did.push(Did::Discard);
            }
            // Only after an update's install held a start off, which no
            // run here does.
            Effect::PressKeys { .. } => unreachable!("no exit presses a key here"),
            Effect::TellStartHeld { .. } => unreachable!("no start is held off here"),
            Effect::Cancel(_) => {
                self.instruction = false;
                self.secret = false;
                self.let_go();
                self.did.push(Did::Cancel);
            }
            Effect::Stop {
                binding_id, end, ..
            } => {
                // A stop of a secret recording shows it first
                // (`coordinator_effects`).
                if std::mem::take(&mut self.secret) {
                    self.did.push(Did::Reveal);
                }
                self.last_end = Some(end.clone());
                let outcome = (!self.only_ends).then(|| self.outcome(&binding_id, &end));
                self.let_go();
                self.instruction = false;
                self.did.extend(outcome.map(Did::End));
                // The dictation is processed before the next one.
                if !self.keep_busy {
                    let next = self.state.on_processing_finished();
                    self.took(next);
                }
            }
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
            self.see_lock();
        }
    }

    fn tap_through(&mut self, id: &str, combo: &str, phase: TapThroughPhase, ms: u64) {
        self.edge(ms);
        let at = self.at(ms);
        let roles = if phase == TapThroughPhase::Pressed {
            crate::start_keys::roles_for(&self.keys, combo, true)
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
        // A tapped key goes to the app in front: handy-keys hands it on,
        // whatever the coordinator made of the tap.
        if phase == TapThroughPhase::Tapped {
            self.did.push(Did::Pass(key_name(combo)));
        }
    }

    /// Handy-keys hands the held-back key to the app: another key went down
    /// before its hold time. Whether it did.
    fn interrupt(&mut self, ms: u64) -> bool {
        match self.held_back.take_if(|back| !back.held) {
            Some(back) => {
                self.tap_through(&back.id, back.combo, TapThroughPhase::Tapped, ms);
                true
            }
            None => false,
        }
    }

    fn recording(&self) -> bool {
        matches!(
            self.state.stage,
            Stage::Recording(_) | Stage::Instruction(_)
        )
    }

    fn binding(&self, combo: &str) -> Option<Binding> {
        let during = self.recording().then_some(self.during.as_slice());
        self.always
            .iter()
            .chain(during.into_iter().flatten())
            .find(|(registered, _)| crate::key_sides::identical_press(registered, combo))
            .map(|(_, binding)| binding.clone())
    }

    /// A command from outside, as `signal_handle` hands it in: as the
    /// profile in use says.
    fn command(&mut self, ms: u64, name: &str) {
        self.time_until(ms);
        let Some((binding_id, end)) =
            crate::start_keys::remote_toggle(&self.values, name == TOGGLE_POST_PROCESS)
        else {
            return;
        };
        self.edge(ms);
        let at = self.at(ms);
        let input = InputEvent {
            binding_id,
            hotkey_string: name.to_string(),
            is_pressed: true,
            hold_threshold: Duration::ZERO,
            external: Some(end.into()),
            received_at: at,
            roles: Roles::default(),
        };
        let secret = self.secret;
        let effect = self.state.on_input(input, at);
        self.took(effect);
        if secret && !self.secret && self.leave.key_after_command {
            self.held_back = None;
        }
    }

    /// A key's edge or a command reaches the coordinator at `ms`: the run
    /// beside it hears of the workflow of the keys that apply now there
    /// and only there (`handle_step`), after a release's grace that ran
    /// out before it (`time_until`), never at the change of the
    /// application in front itself.
    fn edge(&mut self, ms: u64) {
        let at = self.at(ms);
        let keys = self.keys_now();
        self.state
            .follow
            .offer_in(keys.workflow, keys.layer, Some(at));
    }

    /// The keys that apply now, as a key's edge hands them over.
    fn keys_now(&self) -> KeysNow {
        let offered = match &self.changed_here {
            Some((_, changed)) => changed.clone(),
            None => self.workflow.clone(),
        };
        KeysNow {
            workflow: Some(offered),
            layer: Some(format!("profile_{}", self.keys_layer)),
            hold_threshold: Duration::from_millis(HOLD_MS),
        }
    }

    /// While a key holds the recording at `ms`: the end it would make if it
    /// were let go of then, as asked ([`super::if_let_go`]), and the end it
    /// makes when it is; `None`: none.
    pub(super) fn asked_and_let_go(
        &self,
        ms: u64,
    ) -> Option<(Option<EndChoice>, Option<EndChoice>)> {
        let mut today = self.clone().busy();
        today.time_until(ms);
        if !today.state.key_holds() {
            return None;
        }
        let key = match &today.state.instruction {
            Some(press) if today.state.instruction_key_down() => press.key.clone(),
            _ => today.state.hold.as_ref()?.keys.clone(),
        };
        let would = (today.state.clone()).end_if_let_go(today.keys_now(), today.at(ms));
        today.last_end = None;
        today.key(ms, Box::leak(key.into_boxed_str()), false);
        today.time_until(ms + RELEASE_GRACE.as_millis() as u64);
        Some((would, today.last_end))
    }

    /// How the recording that shows at `ms` can end from there: the end the
    /// key that holds it would make by its release, as asked
    /// ([`super::if_let_go`]), and the ends it then makes. The key that
    /// holds it is let go of; where that ends nothing (a tap, which locks
    /// it) or no key holds it, another key of those `down` is let go of, a
    /// command from outside comes, or a shortcut registered then is pressed
    /// by itself, tapped or held: those of all these ways that `taken`
    /// says, by their number. `None`: no recording shows.
    pub(super) fn ways_to_end(
        &self,
        ms: u64,
        down: &[&'static str],
        mut taken: impl FnMut(usize) -> Vec<usize>,
    ) -> Option<WaysToEnd> {
        let mut today = self.clone().busy().only_ends();
        today.time_until(ms);
        if !today.recording() || today.state.is_secret() {
            return None;
        }
        let mut asked = None;
        let mut at = ms;
        let held = today.state.key_holds();
        if held {
            let key = match &today.state.instruction {
                Some(press) if today.state.instruction_key_down() => press.key.clone(),
                _ => today.state.hold.as_ref()?.keys.clone(),
            };
            asked = (today.state.clone()).end_if_let_go(today.keys_now(), today.at(ms));
            today.last_end = None;
            today.feed(Key::Up(ms, Box::leak(key.into_boxed_str())), &[]);
            at += RELEASE_GRACE.as_millis() as u64;
            today.time_until(at);
            if let Some(end) = today.last_end.take() {
                return Some(WaysToEnd {
                    held,
                    asked,
                    ends: vec![("let go".to_string(), end)],
                });
            }
            at += 100;
            today.time_until(at);
            // A hold shortcut's short press, which dropped it.
            if !today.recording() {
                return Some(WaysToEnd {
                    held,
                    asked,
                    ends: Vec::new(),
                });
            }
        }
        let mut ways: Vec<(String, Vec<Key>)> = vec![(
            "command".to_string(),
            vec![Key::Command(at, crate::workflow::TOGGLE)],
        )];
        for combo in down {
            ways.push((format!("{combo} let go"), vec![Key::Up(at, combo)]));
        }
        let main = |combo: &str| combo.rsplit('+').next().unwrap_or(combo).to_string();
        for (combo, _) in today.always.iter().chain(today.during.iter()) {
            if down.iter().any(|down| main(down) == main(combo)) {
                continue;
            }
            let combo: &'static str = Box::leak(combo.clone().into_boxed_str());
            for (how, long) in [("tapped", 60), ("held", 3 * HOLD_MS)] {
                ways.push((
                    format!("{combo} {how}"),
                    vec![Key::Down(at, combo), Key::Up(at + long, combo)],
                ));
            }
        }
        let ends = taken(ways.len())
            .into_iter()
            .filter_map(|way| {
                let (way, keys) = ways[way].clone();
                let mut then = today.clone();
                then.last_end = None;
                for key in keys {
                    then.feed(key, &[]);
                }
                then.time_until(at + 10 * HOLD_MS);
                then.last_end.map(|end| (way, end))
            })
            .collect();
        Some(WaysToEnd { held, asked, ends })
    }

    /// Another key, one no list names, tapped: it reaches the app in front
    /// unless it interrupted a held-back press, which hands both on.
    fn other(&mut self, ms: u64) {
        self.time_until(ms);
        if self.interrupt(ms) {
            self.did.push(Did::Pass(OTHER.to_string()));
        }
    }

    /// Escape pressed: the cancel shortcut, registered while a recording
    /// shows (`coordinator_effects::phase_changed`); else another key.
    fn escape(&mut self, ms: u64) {
        self.time_until(ms);
        if self.interrupt(ms) {
            self.did.push(Did::Pass(OTHER.to_string()));
        }
        if self.state.phase().records_shown() {
            let effect = self.state.on_cancel();
            self.took(Some(effect));
        }
    }

    fn key(&mut self, ms: u64, combo: &'static str, pressed: bool) {
        self.time_until(ms);
        let interrupted = pressed && self.interrupt(ms);
        let at = self.at(ms);
        let Some(binding) = self.binding(combo) else {
            if interrupted {
                // A key DanyWhere has no use for goes on with the held one.
                self.did.push(Did::Pass(OTHER.to_string()));
            }
            return;
        };
        self.edge(ms);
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
                    crate::start_keys::roles_for(&self.keys, combo, true)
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
                self.state.on_instruction_key(
                    &id,
                    combo,
                    pressed,
                    at,
                    Duration::from_millis(HOLD_MS),
                )
            }
        };
        if !pressed {
            self.grace_until = Some(ms + RELEASE_GRACE.as_millis() as u64);
        }
        self.took(effect);
    }

    /// Today's coordinator with `keys`, the profile of `values[0]` in use
    /// at the start, without what `leave` names: what happened, with every
    /// hold time that passed after the last key.
    pub(super) fn run_leaving(
        values: &[ProfileValues],
        platform: KeyPlatform,
        library: KeyboardImplementation,
        leave: Leave,
        keys: &[Key],
    ) -> Vec<Did> {
        let mut today = Self::starting(values[0].clone(), platform, library, leave);
        for key in keys {
            today.feed(*key, values);
        }
        today.finished()
    }

    /// `key` happens; a change of the application in front to the profile
    /// of `profiles[to]`.
    pub(super) fn feed(&mut self, key: Key, profiles: &[ProfileValues]) {
        match key {
            Key::Down(ms, combo) => self.key(ms, combo, true),
            Key::Up(ms, combo) => self.key(ms, combo, false),
            Key::Command(ms, name) => self.command(ms, name),
            Key::Switch(ms, to) => {
                self.time_until(ms);
                self.switch_to(profiles[to].clone(), to);
            }
            Key::Escape(ms) => self.escape(ms),
            Key::Other(ms) => self.other(ms),
        }
        self.see_lock();
        self.state.settle_follow();
        self.rest_takes_the_change();
    }

    /// A locked recording no longer holds on its key: told once, as the
    /// phase turns locked (`coordinator_effects::phase_changed`), also
    /// where a release's grace ran out before the next key; nor on an
    /// instruction key once a tap locked the instruction.
    fn see_lock(&mut self) {
        let locked = self.state.phase().locked();
        if locked && !self.locked && self.held.take().is_some() {
            self.follow_keys();
        }
        self.locked = locked;
        // A tapped instruction key holds it no longer
        // (`EffectRunner::instruction_key_let_go`).
        if self.state.instruction_key_holding().is_none() && self.instruction_held.take().is_some()
        {
            self.follow_keys();
        }
    }

    /// Where the run of the workflow beside the coordinator
    /// ([`super::follow`]) decided otherwise than the coordinator since
    /// [`Self::forget_follow_difference`]: the last such step.
    pub(super) fn follow_difference(&self) -> Option<&str> {
        (self.state.follow.differed > 0)
            .then_some(self.state.follow.last_difference.as_deref())
            .flatten()
    }

    /// The index of the profile in use among those fed in.
    pub(super) fn in_use(&self) -> usize {
        self.values_layer
    }

    /// Whether a recording runs, as the run beside the coordinator follows
    /// it.
    pub(super) fn recording_followed(&self) -> bool {
        self.state.follow.followed().is_some()
    }

    pub(super) fn forget_follow_difference(&mut self) {
        self.state.follow.differed = 0;
    }

    /// After every hold time and grace that passes after the last key:
    /// whether a recording runs, and whether it waits for the release of
    /// a key (its start or hold shortcut's, or its instruction key's) to
    /// end, which, with every key up, would never come: a recording left
    /// hanging.
    pub(super) fn left_running(&self) -> (bool, bool) {
        let mut today = self.clone();
        today.time_until(u64::MAX / 2);
        let state = &today.state;
        let running = state.recording_binding().is_some();
        let waits = running
            && (state.hold.as_ref().is_some_and(|hold| !hold.locked)
                || state
                    .instruction
                    .as_ref()
                    .is_some_and(|press| !press.locked));
        (running, waits)
    }

    /// Whether the keys registered are those of the profile in use, after
    /// every hold time and grace that passes after the last key: nothing
    /// holds them to the profile a recording began in
    /// (`app_profiles::HeldKey::keys_settings`).
    pub(super) fn keys_follow_the_profile_in_use(&self) -> bool {
        let mut today = self.clone();
        today.time_until(u64::MAX / 2);
        today.see_lock();
        Rc::ptr_eq(&today.keys, &today.values)
    }

    /// What happened, with every hold time that passes after the last key.
    pub(super) fn finished(&self) -> Vec<Did> {
        let mut today = self.clone();
        today.time_until(u64::MAX / 2);
        today.did
    }
}

/// The end `end`, made by a key of `read`, in `front`, the profile in use as the
/// recording ends. The rule in the tests' own words: the same key does there what
/// it does there. Where `front` doesn't have it, held stays held: letting go of a
/// key ends as letting go of the first hold shortcut of `front`, and only without
/// one as a press of its first start shortcut, as a press does (without a start
/// shortcut as its first hold shortcut). What of it was an instruction key's stays
/// one's. An end no key made is what it is.
pub(super) fn in_front(read: &ProfileValues, front: &ProfileValues, end: &EndChoice) -> EndChoice {
    let same =
        |one: &str, other: &str| !one.trim().is_empty() && crate::key_sides::same_press(one, other);
    let hold = |keys: &str| {
        let mut holds = front.hold_keys.iter();
        let there = holds.find(|one| same(&one.shortcut, keys));
        there.map(|one| EndChoice::Held(one.id.clone()))
    };
    let first_hold = || Some(EndChoice::Held(front.hold_keys.first()?.id.clone()));
    let first_start = || {
        let first = front.start_keys.first();
        let first = first.map(|one| EndChoice::Start(one.id.clone()));
        let first = first.or_else(first_hold).expect("a key that starts");
        EndChoice::ByNoKey(Box::new(first))
    };
    match end {
        EndChoice::Held(id) => match read.hold_keys.iter().find(|one| one.id == *id) {
            Some(key) => hold(&key.shortcut)
                .or_else(first_hold)
                .unwrap_or_else(first_start),
            None => end.clone(),
        },
        EndChoice::Instruction(id) => {
            let Some(key) = read.instruction_keys.iter().find(|one| one.id == *id) else {
                return end.clone();
            };
            let mut there = front.instruction_keys.iter();
            match there.find(|one| same(&one.shortcut, &key.shortcut)) {
                Some(there) => EndChoice::Instruction(there.id.clone()),
                None => {
                    let first = first_hold().unwrap_or_else(first_start);
                    EndChoice::AfterInstructionKey(Box::new(first))
                }
            }
        }
        EndChoice::Key(id) => match read.end_keys.iter().find(|one| one.id == *id) {
            Some(key) => {
                let mut there = front.end_keys.iter();
                let there = there.find(|one| same(&one.shortcut, &key.shortcut));
                there.map_or_else(first_start, |one| EndChoice::Key(one.id.clone()))
            }
            None => end.clone(),
        },
        EndChoice::Start(id) => match read.start_keys.iter().find(|one| one.id == *id) {
            Some(key) => {
                let mut there = front.start_keys.iter();
                let there = there.find(|one| same(&one.shortcut, &key.shortcut));
                there.map_or_else(first_start, |one| EndChoice::Start(one.id.clone()))
            }
            None => end.clone(),
        },
        _ => end.clone(),
    }
}

/// What an end with `end` of `binding_id` does in a profile of `values` on
/// `platform`, in the instruction (`instruction`): the dictation's snapshot
/// as `actions::stop_transcription` takes it, in settings whose
/// post-processing notice was never told (`not_set_up_notice` decides
/// outside the keys).
pub(super) fn outcome_in(
    values: &ProfileValues,
    platform: KeyPlatform,
    binding_id: &str,
    end: &EndChoice,
    instruction: bool,
) -> Outcome {
    let mut stored: AppSettings = crate::settings::get_default_settings();
    values.apply_to(&mut stored);
    stored.onboarding_completed = true;
    stored.not_set_up_told = false;
    // A changed workflow is the one of `platform`, not of the system this runs on.
    let changed = values.workflow.as_ref();
    let changed = changed.is_some_and(|workflow| !crate::workflow::stored::lossless(workflow));
    let followed = changed.then(|| crate::workflow::Followed {
        layer: stored.active_profile_id.clone(),
        kept: Arc::new(crate::workflow::make(
            values,
            stored.hold_threshold_ms,
            platform,
            KeyboardImplementation::factory_on(platform),
        )),
    });
    let inputs = crate::dictation_snapshot::SnapshotInputs {
        stored: &stored,
        own_profile: None,
        end,
        binding_id,
        transcribed_with_end_values: false,
        streaming: false,
        session: 1,
        cancel_generation: 0,
        collected: &crate::context_collection::NoCollection,
        recording_began_ms: 0,
    };
    let snapshot = crate::dictation_snapshot::build_followed(inputs, followed.as_ref());
    let snapshot = if instruction {
        snapshot.with_spoken_instruction(false)
    } else {
        snapshot
    };
    let append = crate::append_text::for_value(&snapshot.end.append_text);
    let after_use = crate::context_collection::AFTER_USE;
    Outcome {
        post: snapshot.post_process.then(|| Post {
            instruction,
            prompt: Some(crate::end_steps::recorded_prompt_id(&snapshot.end))
                .filter(|prompt| !prompt.is_empty()),
            earlier: snapshot.with_context,
            context: snapshot.pieces_go(),
        }),
        insert: true,
        text: append.text,
        keys: append.keys.iter().map(|key| key.name(platform)).collect(),
        // The text pieces go in with every dictation
        // (`DictationSnapshot::text_pieces`).
        text_pieces: true,
        text_after: if after_use.stays_disabled {
            "disabled"
        } else {
            "removed"
        }
        .to_string(),
        // Context stays until the person removes it.
        context_after: "kept".to_string(),
    }
}
