//! Today's flow, the real one: the coordinator's own steps
//! ([`handle_step`], and [`recover_after_panic`] as its thread calls it),
//! told of keys as the app tells it. Around it stands what the app has:
//!
//! - [`App`] registers the shortcuts as `shortcut::profile_sync` does;
//! - [`HeldKey`] keeps the keys of the profile a recording began in while
//!   the key that holds it means nothing in the one in front
//!   (`app_ports::held_key`);
//! - the keyboard reports a key to whoever has it registered as it goes down,
//!   holds back a hold shortcut's press on macOS as handy-keys does, and
//!   reports nothing of a key taken off while it was down;
//! - the microphone is the recorder's: open from a start on until a stop, a
//!   discard or any cancel, whatever the coordinator takes it to be.
//!
//! - an update holds starts off on the coordinator's own board, and while
//!   another app holds the keys (Secure Input) they come through the system's
//!   shortcuts, those left out as `secure_input` leaves them out.
//!
//! Left out: a key's bouncing in the keyboard library, and the time the app
//! itself takes.

use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex};

use super::super::super::by_rules::control::Control;
use super::super::today::{outcome_in, Outcome};
use super::super::workflow_states::app::{worked_out, App};
use super::super::*;
use super::{Flow, Recorded, Seen, Setup, Shown, Stands, What, HOLD_MS};
use crate::app_profiles::{in_the_profile_it_ends_in, DictationProfile, HeldKey};
use crate::append_text::KeyPlatform;
use crate::key_combo::rules::heard_under_secure_input;
use crate::key_sides::identical_press;
use crate::profiles::{ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::{AppSettings, KeyboardImplementation, ShortcutBinding};
use crate::tray_state::TrayIconState;
use crate::workflow::edit::Edit;
use crate::workflow::registration::registered_now;
use crate::workflow::{stored, Followed, Kept, REST, TOGGLE_POST_PROCESS};

/// The ends worked out already, by all that decides them: one takes far
/// longer than everything before it.
pub(super) type Outcomes = Arc<Mutex<HashMap<String, Outcome>>>;

/// [`HeldKey`], which can be copied: what it was told since it was let go of.
#[derive(Default)]
pub(in super::super) struct Holds {
    pub(in super::super) key: HeldKey,
    told: Vec<Told>,
}

#[derive(Clone)]
pub(in super::super) enum Told {
    Holds(String, Arc<ProfileValues>, String),
    Instruction(String, Arc<ProfileValues>, String),
    Locked,
    InstructionLetGo,
}

impl Holds {
    /// Whether the keys that apply may be others now.
    pub(in super::super) fn hears(&mut self, told: Told) -> bool {
        let changed = match &told {
            Told::Holds(keys, values, layer) => {
                let holds = self.key.holds(keys, (**values).clone());
                if holds {
                    self.key.began_in(layer);
                }
                false
            }
            Told::Instruction(id, values, layer) => {
                let fresh = !self.key.is_held();
                if self.key.instruction_holds(id, (**values).clone()) && fresh {
                    self.key.began_in(layer);
                }
                false
            }
            Told::Locked => self.key.locked(),
            Told::InstructionLetGo => self.key.instruction_let_go(),
        };
        self.told.push(told);
        changed
    }

    pub(in super::super) fn let_go(&mut self) -> bool {
        self.told.clear();
        self.key.let_go()
    }
}

impl Clone for Holds {
    fn clone(&self) -> Self {
        let mut copy = Self::default();
        for told in &self.told {
            copy.hears(told.clone());
        }
        copy
    }
}

/// The app around the coordinator.
#[derive(Clone)]
struct Side {
    app: App,
    holds: Holds,
    /// The profile of the app in front; none: the defaults.
    front: Option<String>,
    /// The settings with the values of each profile that was in front, until
    /// they change.
    applied: HashMap<Option<String>, Arc<AppSettings>>,
    outcomes: Outcomes,
    /// The layer the recording began in, and the binding it runs under.
    began: String,
    binding: String,
    /// The exit the recording ends through, told before its end.
    ended: Option<(Followed, String)>,
    opens: bool,
    /// Whether a recording can be cut for its instruction.
    cuts: bool,
    microphone: bool,
    secret: bool,
    instruction: bool,
    phase: DictationPhase,
    /// The next question for the workflow panics.
    breaks: bool,
    /// Another app holds the keys.
    locked: bool,
    now: u64,
    seen: Vec<(u64, Seen)>,
}

impl Side {
    fn sees(&mut self, seen: Seen) {
        self.seen.push((self.now, seen));
    }

    fn values_of(&self, layer: &str) -> ProfileValues {
        let settings = &self.app.settings;
        let own = settings.profiles.iter().find(|one| one.id == layer);
        let now = crate::app_profiles::with_values(settings, own.map(|one| &one.values));
        ProfileValues::from_settings(&now)
    }

    fn front(&self) -> String {
        let default = || DEFAULT_PROFILE_ID.to_string();
        self.front.clone().unwrap_or_else(default)
    }

    /// The layer whose keys apply (`held_key::keys_and_layer`).
    fn layer(&mut self) -> String {
        let settings = &self.app.settings;
        let front = self.front.clone();
        let applies = self.applied.entry(front.clone()).or_insert_with(|| {
            let mut profiles = settings.profiles.iter();
            let own = front.and_then(|id| profiles.find(|one| one.id == id));
            let values = own.map(|one| &one.values);
            Arc::new(crate::app_profiles::with_values(settings, values))
        });
        let applies = applies.clone();
        let key = &self.holds.key;
        worked_out(self.app.by_rules, || key.keys_layer(&applies, self.front()))
    }

    /// One pass of the shortcuts, for the keys that apply now.
    fn follow_keys(&mut self) {
        let layer = self.layer();
        self.app.layer = (layer != DEFAULT_PROFILE_ID).then_some(layer);
        self.app.sync();
    }

    fn hears(&mut self, told: Told) {
        if self.holds.hears(told) {
            self.follow_keys();
        }
    }

    fn let_go(&mut self) {
        if self.holds.let_go() {
            self.follow_keys();
        }
    }

    fn key_holds(&mut self, keys: &str) {
        let layer = self.layer();
        self.began = layer.clone();
        let values = Arc::new(ProfileValues::from_settings(&self.app.keys()));
        self.hears(Told::Holds(keys.to_string(), values, layer));
    }

    fn starts(&mut self, binding_id: &str, keys: &str, what: Recorded) -> bool {
        if !self.opens {
            self.sees(Seen::NotOpened);
            return false;
        }
        self.binding = binding_id.to_string();
        self.microphone = true;
        self.instruction = what == Recorded::Instruction;
        self.key_holds(keys);
        self.sees(Seen::Begins(what));
        true
    }

    /// What the dictation does with `end`: as `app_profiles::settle_at_end`
    /// and `actions::stop_transcription` read it.
    fn outcome(
        &self,
        binding_id: &str,
        end: &EndChoice,
        ended: Option<&(Followed, String)>,
    ) -> Outcome {
        let (began, front) = (self.began.clone(), self.front());
        let way = (
            ended.map(|(ran, exit)| (&ran.layer, exit)),
            self.instruction,
        );
        let key = format!("{began} {front} {binding_id} {end:?} {way:?}");
        if let Some(known) = self.outcomes.lock().unwrap().get(&key) {
            return known.clone();
        }
        let profile = |id: String| DictationProfile {
            values: self.values_of(&id),
            id,
        };
        let (began, front) = (profile(began), profile(front));
        let end = worked_out(self.app.by_rules, || {
            let ways = [Some(&began), Some(&front)];
            in_the_profile_it_ends_in(&self.app.settings, ways, end, ended)
        });
        let platform = self.app.platform;
        let outcome = outcome_in(&front.values, platform, binding_id, &end, self.instruction);
        self.outcomes.lock().unwrap().insert(key, outcome.clone());
        outcome
    }

    /// Whether a press of `binding_id` ends the recording while another app
    /// holds the keys (`coordinator_effects::roles`).
    fn way_out(&self, kept: &Kept, keys: &AppSettings, binding_id: &str) -> bool {
        if !self.locked {
            return false;
        }
        let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::Tauri);
        let starting = crate::start_keys::bindings_to_register(&keys.start_keys, &keys.hold_keys);
        let wanted = registered_now(starting, keys, true, REST, platform, library, kept);
        let circle = self.app.standing.circle_of(kept);
        let does = crate::key_lock::Does::of(&wanted, kept, Some(circle));
        let uncovered: Vec<String> = wanted
            .iter()
            .filter(|(_, one)| !heard_under_secure_input(&one.current_binding))
            .map(|(id, _)| id.clone())
            .collect();
        crate::key_lock::way_out(&uncovered, &does, binding_id)
    }

    fn ends(&mut self) {
        self.microphone = false;
        self.secret = false;
        self.instruction = false;
    }
}

impl EffectRunner for Side {
    fn start(&mut self, binding_id: &str, hotkey: &str) -> bool {
        self.starts(binding_id, hotkey, Recorded::Text)
    }
    fn start_instruction(&mut self, binding_id: &str, hotkey: &str) -> bool {
        self.starts(binding_id, hotkey, Recorded::Instruction)
    }
    /// It counts as begun even where the microphone failed: that is told
    /// once it shows (`coordinator_effects`).
    fn start_secret(&mut self, binding_id: &str, hotkey: &str) -> bool {
        self.binding = binding_id.to_string();
        self.microphone = self.opens;
        self.secret = true;
        self.key_holds(hotkey);
        self.sees(Seen::Begins(Recorded::Secret));
        true
    }
    fn reveal(&mut self, _binding_id: &str) -> bool {
        self.secret = false;
        self.sees(if self.microphone {
            Seen::Shows
        } else {
            Seen::NotOpened
        });
        self.microphone
    }
    fn begin_instruction(&mut self, _: &str, id: &str, _: Instant) -> bool {
        let front = self.values_of(&self.front());
        let mut now = self.app.settings.clone();
        front.apply_to(&mut now);
        let began = self.values_of(&self.began).instruction_keys;
        if !self.cuts || !crate::instruction_keys::is_taken_now(&now, None, &began, id) {
            return false;
        }
        self.instruction = true;
        self.sees(Seen::GoesOn);
        true
    }
    fn instruction_key_holds(&mut self, id: &str) {
        let layer = self.layer();
        let values = Arc::new(ProfileValues::from_settings(&self.app.keys()));
        self.hears(Told::Instruction(id.to_string(), values, layer));
    }
    fn instruction_key_let_go(&mut self) {
        self.hears(Told::InstructionLetGo);
    }
    fn ended_through(&mut self, followed: Followed, exit: String) {
        self.ended = Some((followed, exit));
    }
    fn stop(&mut self, binding_id: &str, _hotkey: &str, end: &EndChoice) {
        self.let_go();
        if self.secret {
            self.reveal(binding_id);
        }
        let ended = self.ended.take();
        let outcome = self.outcome(binding_id, end, ended.as_ref());
        self.ends();
        self.sees(Seen::Ends(outcome));
    }
    fn discard(&mut self, _binding_id: &str) {
        self.let_go();
        self.ends();
        self.sees(Seen::Dropped);
    }
    fn cancel(&mut self, cancelling: &Cancelling) {
        self.let_go();
        self.ends();
        let recording = cancelling.recording;
        let work = cancelling.processing && !cancelling.again;
        if recording || work {
            self.sees(Seen::Cancelled { recording, work });
        }
    }
    fn panicked(&mut self) {
        self.ends();
        self.sees(Seen::BrokeOff);
    }
    fn phase(&mut self, phase: RecordingPhase) {
        if phase == RecordingPhase::StartFailed {
            self.let_go();
        }
    }
    fn phase_changed(&mut self, from: DictationPhase, to: DictationPhase) {
        self.phase = to;
        let change = PhaseChange::between(from, to);
        if change.locked == Some(true) {
            self.hears(Told::Locked);
        }
        if let Some(shown) = change.recording_shown {
            self.app.recording = shown;
            self.app.sync();
        }
        if change.went_idle {
            self.let_go();
        }
    }
    fn roles(&mut self, binding_id: &str) -> Roles {
        let (kept, keys) = (self.app.kept(), self.app.keys());
        Roles {
            way_out: self.way_out(&kept, &keys, binding_id),
            ..crate::workflow::roles::roles(&kept, &keys, binding_id)
        }
    }
    fn start_held(&mut self, _binding_id: &str) {
        self.sees(Seen::StartHeld);
    }
    fn workflow(&mut self) -> Option<Arc<Kept>> {
        assert!(!std::mem::take(&mut self.breaks), "it breaks, as asked");
        Some(self.app.kept())
    }
    fn keys_are_heard(&self) -> bool {
        let (platform, library) = (self.app.platform, self.app.library);
        crate::workflow::view::keys_unheard(library, platform, false).is_none()
    }
    fn workflow_layer(&mut self) -> Option<String> {
        Some(self.layer())
    }
    fn is_followed(&mut self, before: &Kept) -> bool {
        self.app.is_followed(before)
    }
    fn workflow_followed(&mut self, followed: Option<Followed>) {
        if self.app.followed != followed {
            self.app.followed = followed;
            self.app.sync();
        }
    }
    fn stands(&mut self, standing: &Standing) {
        self.app.standing = standing.clone();
        self.app.sync();
    }
}

/// How the keyboard library takes a key that is down.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Press {
    /// It reports the press and the release.
    Plain,
    /// Held back until its hold time.
    Back,
    /// Held back, and past its hold time.
    Held,
    /// The app's in front.
    Theirs,
}

#[derive(Clone)]
struct Down {
    keys: String,
    since: u64,
    press: Press,
    /// For how long the library holds it back, where it does.
    back_ms: u64,
}

/// The keyboard, the coordinator's thread and the app.
#[derive(Clone)]
pub(super) struct Today {
    side: Side,
    state: CoordinatorState,
    reported: Reported,
    /// The board the coordinator publishes on; a copy of the flow shares it,
    /// so what an update holds off is played without copies.
    board: PhaseBoard,
    t0: Instant,
    down: Vec<Down>,
    /// The layer whose keys applied when the coordinator was told last.
    told: String,
    /// How often the workflow was changed.
    changes: u64,
    /// The number of the offer that stands, and of the last that did.
    offer: Option<u32>,
    withdrawn: Option<u32>,
    /// The run by the rules, where it decides instead of the coordinator.
    rules: Option<Box<Control<Side>>>,
}

impl Today {
    fn at(&self) -> Instant {
        self.t0 + Duration::from_millis(self.side.now)
    }

    /// One step of the coordinator's thread (`handle::with_runner`).
    fn take(&mut self, step: Step) {
        if self.rules.is_some() {
            return self.take_by_rules(step);
        }
        let (side, state, reported) = (&mut self.side, &mut self.state, &mut self.reported);
        let handled = catch_unwind(AssertUnwindSafe(|| {
            handle_step(side, state, reported, step);
        }));
        if handled.is_err() {
            recover_after_panic(&mut self.side, &mut self.state, &mut self.reported);
        }
        self.look_at_offer();
        self.tell_of_another_layer();
    }

    /// A pass of the shortcuts after which another layer's keys apply tells the
    /// coordinator (`app_ports::workflow_circle::tell`), as when the key that
    /// kept those of the layer before goes up.
    fn tell_of_another_layer(&mut self) {
        if self.told != self.side.app.layer_name() {
            self.workflow_changed();
        }
    }

    /// The same with the run by the rules deciding (`by_rules::control::run`).
    fn take_by_rules(&mut self, step: Step) {
        let command = match step {
            Step::Command(command) => Some(command),
            _ => None,
        };
        let at = self.at();
        let Some(mut control) = self.rules.take() else {
            return;
        };
        std::mem::swap(&mut control.runner, &mut self.side);
        if catch_unwind(AssertUnwindSafe(|| control.take(command, at))).is_err() {
            control.recover();
        }
        // A pass of the shortcuts that finds another workflow's keys to apply
        // than the run's says so (`profile_sync::tell_the_rules`); a run that
        // stays in its own for now asks for no other pass.
        loop {
            let before = control.runner.app.standing.clone();
            let kept = control.runner.app.kept();
            if before.keys_are_of(&kept) {
                break;
            }
            control.take(Some(Command::WorkflowChanged), at);
            if control.runner.app.standing == before {
                break;
            }
        }
        std::mem::swap(&mut control.runner, &mut self.side);
        if self.offer != control.offer {
            self.withdrawn = self.offer.or(self.withdrawn);
            self.offer = control.offer;
        }
        self.rules = Some(control);
    }

    /// The same app and keyboard, with the run by the rules deciding.
    pub(super) fn by_rules(mut self, setup: &Setup) -> Self {
        self.side.app = setup.app_by_rules.clone();
        let control = Control::new(self.side.clone(), self.board.clone());
        self.rules = Some(Box::new(control));
        // The app's start makes a first pass.
        self.take_by_rules(Step::Command(Command::WorkflowChanged));
        self
    }

    fn next_deadline(&self) -> Option<(Instant, Step)> {
        match &self.rules {
            Some(control) => control.rules.next_due().map(|at| (at, Step::TimePassed)),
            None => self.state.next_deadline(),
        }
    }

    /// Whether "Insert" is offered now. The coordinator works it out by the
    /// real clock, which is far ahead of this one: every hold time would have
    /// passed for it. So it is worked out again here, as its thread does.
    fn look_at_offer(&mut self) {
        let at = self.at();
        self.state.look_at_offer(at, self.side.keys_are_heard());
        let stands = self.state.offering.stands;
        if self.offer != stands {
            self.withdrawn = self.offer.or(self.withdrawn);
            self.offer = stands;
        }
    }

    fn command(&mut self, command: Command) {
        self.take(Step::Command(command));
    }

    fn registered_on(&self, keys: &str) -> Option<ShortcutBinding> {
        let mut registered = self.side.app.registered.values();
        let found = registered.find(|one| identical_press(&one.current_binding, keys));
        found.cloned()
    }

    fn input(&self, binding_id: String, keys: &str, is_pressed: bool) -> InputEvent {
        InputEvent {
            binding_id,
            hotkey_string: keys.to_string(),
            is_pressed,
            hold_threshold: Duration::from_millis(HOLD_MS),
            external: None,
            received_at: self.at(),
            roles: Roles::default(),
        }
    }

    fn tap_through(&mut self, keys: &str, phase: TapThroughPhase) {
        self.tap_through_of(self.registered_on(keys), keys, phase);
    }

    fn tap_through_of(
        &mut self,
        binding: Option<ShortcutBinding>,
        keys: &str,
        phase: TapThroughPhase,
    ) {
        if let Some(binding) = binding {
            let mut input = self.input(binding.id, keys, phase == TapThroughPhase::Pressed);
            input.hold_threshold = Duration::ZERO;
            self.command(Command::TapThrough { input, phase });
        }
        if phase == TapThroughPhase::Tapped {
            self.side.sees(Seen::ToApp(keys.to_string()));
        }
    }

    /// The edge of `binding`'s key (`shortcut::handler`).
    fn edge(&mut self, binding: &ShortcutBinding, keys: &str, is_pressed: bool) {
        let received_at = self.at();
        let hold_threshold = Duration::from_millis(HOLD_MS);
        let key = keys.to_string();
        let command = if let Some(id) = crate::end_keys::end_id_of(&binding.id) {
            Command::EndKey {
                end_id: id.to_string(),
                key,
                is_pressed,
                hold_threshold,
                received_at,
            }
        } else if let Some(id) = crate::instruction_keys::instruction_id_of(&binding.id) {
            Command::InstructionKey {
                instruction_id: id.to_string(),
                key,
                is_pressed,
                hold_threshold,
                received_at,
            }
        } else {
            Command::Input(self.input(binding.id.clone(), keys, is_pressed))
        };
        self.command(command);
    }

    /// Another key goes down: one held back goes to the app in front.
    fn another_key(&mut self) {
        let held_back = self.down.iter_mut().find(|down| down.press == Press::Back);
        let Some(down) = held_back else { return };
        down.press = Press::Theirs;
        let keys = down.keys.clone();
        self.tap_through(&keys, TapThroughPhase::Tapped);
    }

    fn press(&mut self, keys: &str) {
        self.down.retain(|down| down.keys != keys);
        // The library looks the combination up as it goes down (handy-keys'
        // `tap_key`): what the app registers once it hears that this press gave
        // back one held back comes too late for it.
        let binding = self.registered_on(keys);
        let holds_back = |binding| self.side.app.holds_back(binding);
        let back_ms = binding.as_ref().and_then(holds_back);
        // A recording that shows pauses the holding back.
        let paused = self.side.app.recording;
        self.another_key();
        let press = match (&binding, back_ms) {
            (None, _) => Press::Theirs,
            (_, Some(_)) if paused => Press::Held,
            (_, Some(_)) => Press::Back,
            (_, None) => Press::Plain,
        };
        self.down.push(Down {
            keys: keys.to_string(),
            since: self.side.now,
            press: press.clone(),
            back_ms: back_ms.unwrap_or(HOLD_MS),
        });
        match (press, binding) {
            (Press::Plain, Some(binding)) => self.edge(&binding, keys, true),
            (Press::Back, binding) => self.tap_through_of(binding, keys, TapThroughPhase::Pressed),
            (Press::Held, binding) => {
                self.tap_through_of(binding.clone(), keys, TapThroughPhase::Pressed);
                self.tap_through_of(binding, keys, TapThroughPhase::Held);
            }
            _ => self.side.sees(Seen::ToApp(keys.to_string())),
        }
    }

    fn release(&mut self, keys: &str) {
        let main = |keys: &str| keys.rsplit('+').next().unwrap_or(keys).to_string();
        let at = self.down.iter().rposition(|down| down.keys == keys);
        let of_main = |down: &Down| main(&down.keys) == main(keys);
        let Some(at) = at.or_else(|| self.down.iter().rposition(of_main)) else {
            return;
        };
        let down = self.down.remove(at);
        match down.press {
            Press::Back => self.tap_through(&down.keys, TapThroughPhase::Tapped),
            Press::Held => self.tap_through(&down.keys, TapThroughPhase::Released),
            // One no longer registered is reported to nobody.
            Press::Plain => {
                if let Some(binding) = self.registered_on(&down.keys) {
                    self.edge(&binding, &down.keys, false);
                }
            }
            Press::Theirs => {}
        }
    }

    fn outside(&mut self, binding_id: String, name: &str, from: External) {
        let mut input = self.input(binding_id, name, true);
        input.hold_threshold = Duration::ZERO;
        input.external = Some(from);
        self.command(Command::Input(input));
    }

    /// The workflow and the values of the profile in front, whichever
    /// key holds the recording (`signal_handle::workflow_now`).
    fn in_front(&mut self) -> (Arc<Kept>, ProfileValues) {
        let values = self.side.values_of(&self.side.front());
        let mut app = self.side.app.clone();
        app.layer = self.side.front.clone();
        app.followed = None;
        (app.kept(), values)
    }

    /// The settings are changed and stored.
    fn changed(&mut self) {
        let platform = self.side.app.platform;
        let mut settings = self.side.app.settings.clone();
        self.changes += 1;
        let edit = Edit::SetHoldMs {
            ms: HOLD_MS + self.changes,
        };
        worked_out(self.side.app.by_rules, || {
            stored::edit_layer(&mut settings, DEFAULT_PROFILE_ID, &edit, platform)
                .unwrap_or_else(|refused| panic!("the page takes another hold time: {refused}"));
            stored::settle(&mut settings, platform, None);
        });
        let anew = App::new(&settings, platform, self.side.app.library);
        let anew = match self.side.app.by_rules {
            true => anew.by_rules(),
            false => anew.by_the_older_way(),
        };
        let (standing, followed) = (
            self.side.app.standing.clone(),
            self.side.app.followed.clone(),
        );
        let (registered, recording) = (self.side.app.registered.clone(), self.side.app.recording);
        self.side.app = anew;
        self.side.applied.clear();
        self.side.app.standing = standing;
        self.side.app.followed = followed;
        self.side.app.registered = registered;
        self.side.app.recording = recording;
        self.side.follow_keys();
        self.workflow_changed();
    }

    /// What the overlay's pill asks (`overlay::follow::name_profile`).
    fn looks(&mut self) {
        let keys = KeysNow {
            workflow: Some(self.side.app.kept()),
            layer: Some(self.side.layer()),
            hold_threshold: Duration::from_millis(HOLD_MS),
        };
        let end = self.board.end_if_let_go(|| keys, self.at());
        let side = &self.side;
        let end = end.map(|(end, ended)| side.outcome(&side.binding, &end, ended.as_ref()));
        self.side.sees(Seen::WouldEnd(end));
    }

    fn workflow_changed(&mut self) {
        self.told = self.side.app.layer_name();
        self.command(Command::WorkflowChanged);
        // The offer follows the keys that apply ahead of the run: by this
        // clock too.
        if self.state.recording_binding().is_some() {
            let (kept, layer) = (self.side.app.kept(), self.side.layer());
            let at = self.at();
            self.state.applies_ahead(Some(kept), Some(layer), at);
            self.look_at_offer();
        }
    }
}

impl Flow for Today {
    fn begin(setup: &Setup) -> Self {
        let board = PhaseBoard::default();
        Self {
            side: Side {
                app: setup.app.clone(),
                holds: Holds::default(),
                front: None,
                applied: HashMap::new(),
                outcomes: setup.outcomes.clone(),
                began: DEFAULT_PROFILE_ID.to_string(),
                binding: String::new(),
                ended: None,
                opens: true,
                cuts: true,
                microphone: false,
                secret: false,
                instruction: false,
                phase: DictationPhase::Idle,
                breaks: false,
                locked: false,
                now: 0,
                seen: Vec::new(),
            },
            state: CoordinatorState::new(),
            reported: Reported::on(board.clone()),
            board,
            // Behind the real clock, which some steps still read.
            t0: Instant::now() - Duration::from_secs(1800),
            down: Vec::new(),
            told: DEFAULT_PROFILE_ID.to_string(),
            changes: 0,
            offer: None,
            withdrawn: None,
            rules: None,
        }
    }

    fn until(&mut self, ms: u64) {
        loop {
            let held_back = self.down.iter().find(|down| down.press == Press::Back);
            let held = held_back.map(|down| down.since + down.back_ms);
            let due = self.next_deadline().map(|(at, step)| {
                let at = at.saturating_duration_since(self.t0).as_millis() as u64;
                (at.max(self.side.now), step)
            });
            match (held, due) {
                (Some(at), due) if at <= ms && due.as_ref().is_none_or(|due| at <= due.0) => {
                    self.side.now = self.side.now.max(at);
                    let mut down = self.down.iter_mut();
                    let down = down.find(|down| down.press == Press::Back).unwrap();
                    down.press = Press::Held;
                    let keys = down.keys.clone();
                    self.tap_through(&keys, TapThroughPhase::Held);
                }
                (_, Some((at, step))) if at <= ms => {
                    self.side.now = at;
                    match step {
                        Step::LookAtOffer => self.look_at_offer(),
                        step => self.take(step),
                    }
                }
                _ => break,
            }
        }
        self.side.now = self.side.now.max(ms);
    }

    fn happens(&mut self, what: &What) {
        match what {
            What::Press(keys) => self.press(keys),
            What::Release(keys) => self.release(keys),
            What::ReleaseLost(keys) => self.down.retain(|down| down.keys != *keys),
            What::Command(name) => {
                let (kept, values) = self.in_front();
                let post_process = *name == TOGGLE_POST_PROCESS;
                let command = crate::workflow::commands::command(&kept, &values, post_process);
                let binding_id = command.binding_id.clone();
                let binding_id = binding_id.unwrap_or_else(|| command.name.to_string());
                self.outside(binding_id, command.name, External::Command(command));
            }
            What::Field => {
                let (kept, values) = self.in_front();
                if let Some(toggle) = crate::workflow::commands::remote(&kept, &values, false) {
                    let end = External::Own(toggle.end);
                    self.outside(toggle.binding_id, "instruction field", end);
                }
            }
            What::Escape => {
                self.another_key();
                // Registered while a recording shows, and never on Linux
                // (`shortcut::cancel`).
                let linux = self.side.app.platform == crate::append_text::KeyPlatform::Linux;
                if self.side.app.recording && !linux {
                    self.command(Command::Cancel);
                } else {
                    self.side.sees(Seen::ToApp("escape".to_string()));
                }
            }
            What::Cancel => self.command(Command::Cancel),
            // The flow tells its end the same way, whatever came of it.
            What::Finished | What::Failed => self.command(Command::ProcessingFinished),
            What::Profile(front) => {
                self.side.front = front.map(str::to_string);
                self.side.follow_keys();
                self.workflow_changed();
            }
            What::Insert | What::InsertLate => {
                let turn = match what {
                    What::Insert => self.offer,
                    _ => self.withdrawn,
                };
                if let Some(turn) = turn {
                    self.command(Command::InsertRecording { turn });
                }
            }
            What::Microphone(opens) => self.side.opens = *opens,
            What::Cut(cuts) => self.side.cuts = *cuts,
            What::ToRest => self.command(Command::ToRest),
            What::Changed => self.changed(),
            What::Breaks => {
                self.side.breaks = true;
                self.command(Command::ToRest);
            }
            What::ServiceEnds => {
                let (_, values) = self.in_front();
                let end = crate::start_keys::service_end(&values, false);
                self.command(Command::Finish { end });
            }
            What::ServiceStarts => {
                let (_, values) = self.in_front();
                if let Some(binding_id) = crate::start_keys::service_start_binding(&values, false) {
                    self.command(Command::StartLocked { binding_id });
                }
            }
            What::CopyLast => self.command(Command::Finish { end: None }),
            What::Button => self.command(Command::Finish {
                end: Some(EndChoice::InsertOnly),
            }),
            What::PostProcesses => self.command(Command::FlowStep(FlowStep::PostProcessing)),
            What::Inserting => self.command(Command::Inserting),
            What::Inserted => self.command(Command::Inserted),
            What::StartsHeld(true) => {
                self.board.hold_starts_if_idle();
            }
            What::StartsHeld(false) => self.board.release_starts(),
            What::Locked(locked) => {
                self.side.locked = *locked;
                self.side.app.locks(*locked);
            }
            What::Looks => self.looks(),
            What::Away | What::Waits => {}
        }
    }

    fn seen(&mut self) -> Vec<(u64, Seen)> {
        std::mem::take(&mut self.side.seen)
    }

    fn stands(&mut self) -> Stands {
        let app = &mut self.side.app;
        let kept = app.kept();
        let (records, secret) = match &self.rules {
            Some(control) => match control.phase() {
                DictationPhase::Recording { shown, .. } => (true, !shown),
                _ => (false, false),
            },
            None => (
                self.state.recording_binding().is_some(),
                self.state.is_secret(),
            ),
        };
        let circle = app.standing.circle_of(&kept);
        let name = kept.made.workflow.circle_name(circle);
        let mut keys: Vec<String> = app
            .registered
            .values()
            .map(|one| one.current_binding.clone())
            .collect();
        if app.recording && app.platform != crate::append_text::KeyPlatform::Linux {
            keys.push("escape".to_string());
        }
        keys.sort();
        Stands {
            records: records.then_some({
                if secret {
                    Recorded::Secret
                } else if self.side.instruction {
                    Recorded::Instruction
                } else {
                    Recorded::Text
                }
            }),
            microphone: self.side.microphone,
            shown: match self.side.phase.tray() {
                TrayIconState::Recording => Shown::Records,
                TrayIconState::Transcribing => Shown::Works,
                _ => Shown::Nothing,
            },
            offers: self.offer.is_some(),
            held: matches!(
                self.side.phase,
                DictationPhase::Recording { locked: false, .. }
            ),
            state: (circle != REST).then(|| name.unwrap_or("a state").to_string()),
            keys,
        }
    }

    fn circle(&mut self) -> u32 {
        let app = &mut self.side.app;
        let kept = app.kept();
        app.standing.circle_of(&kept)
    }
}

/// What isn't registered as it goes down is the app's in front, also where the
/// press gives back a key held back and is registered right after it.
#[test]
fn a_key_registered_only_after_its_press_is_the_app_s_in_front() {
    use crate::append_text::KeyPlatform::Macos;
    use crate::settings::KeyboardImplementation::HandyKeys;
    let setup = super::setups::secret(Macos, HandyKeys);
    let start = "ctrl+space".to_string();
    for (was_registered, comes) in [
        (true, Seen::Begins(Recorded::Text)),
        (false, Seen::ToApp(start.clone())),
    ] {
        let mut flow = Today::begin(&setup).by_rules(&setup);
        flow.happens(&What::Press("ctrl+x".to_string()));
        assert_eq!(flow.stands().records, Some(Recorded::Secret));
        if !was_registered {
            let others = |one: &mut ShortcutBinding| one.current_binding != start;
            flow.side.app.registered.retain(|_, one| others(one));
        }
        flow.seen();
        flow.until(90);
        flow.happens(&What::Press(start.clone()));
        let seen: Vec<Seen> = flow.seen().into_iter().map(|(_, seen)| seen).collect();
        let given_back = Seen::ToApp("ctrl+x".to_string());
        assert_eq!(seen, [Seen::Dropped, given_back, comes]);
        assert!(flow.registered_on(&start).is_some(), "it is by now");
    }
}
