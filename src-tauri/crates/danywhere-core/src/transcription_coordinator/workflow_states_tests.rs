//! Circles without a recording beside rest, the whole way the app goes: a
//! person adds boxes on the page "Workflow" (`stored::edit_layer`), the
//! settings are stored and read again, the shortcuts are registered as
//! `shortcut::profile_sync` does (`registration::registered_now`,
//! `registration::keep_held`), keys go down and up on a keyboard that knows
//! only what is registered, and the coordinator's own thread steps
//! ([`handle_step`]) say what happens. On every system with every keyboard
//! library, or with the rules of one where the others differ.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use super::today::HOLD_MS;
use super::workflow_proof::{facts, library_name, system_name, LIBRARIES, SYSTEMS};
use super::*;
use crate::append_text::KeyPlatform;
use crate::key_combo::registration::{key_registration, KeyRegistration};
use crate::key_sides::identical_press;
use crate::profiles::{ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::{AppSettings, KeyboardImplementation, ShortcutBinding};
use crate::workflow::edit::{Edit, Target};
use crate::workflow::registration::{keep_held, library_takes, registered_now, with_held};
use crate::workflow::{
    during_recording, stored, Action, CircleChange, Exit, Followed, Kept, KeptWorkflows, On,
    Step as WorkflowStep, REST,
};

pub(super) const WORK: &str = "profile_1795300000001";

/// The app around the coordinator, as `coordinator_effects` and
/// `shortcut::profile_sync` are: it keeps the settings, the workflows and
/// what is registered.
#[derive(Clone)]
pub(super) struct App {
    pub settings: AppSettings,
    /// The profile whose keys apply, none for the defaults.
    pub layer: Option<String>,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    /// Another app holds the keys (macOS Secure Input): the shortcuts come
    /// through the system's (`profile_sync::shadows_in`).
    locked: bool,
    /// The workflow of each layer asked for, until the settings change.
    fresh: BTreeMap<String, Arc<Kept>>,
    /// What each of them is with the system's shortcuts, kept as long.
    through_system: Vec<(Arc<Kept>, Arc<Kept>)>,
    followed: Option<Followed>,
    pub standing: Standing,
    pub registered: BTreeMap<String, ShortcutBinding>,
    recording: bool,
    /// Whether the microphone opens.
    pub opens: bool,
    pub did: Vec<String>,
    /// The bindings each pass took off and registered.
    pub passes: Vec<(Vec<String>, Vec<String>)>,
}

impl App {
    pub(super) fn keys(&self) -> AppSettings {
        let profile = self.layer.as_ref().map(|id| {
            self.settings
                .profiles
                .iter()
                .find(|one| one.id == *id)
                .unwrap()
        });
        crate::app_profiles::with_values(&self.settings, profile.map(|one| &one.values))
    }

    /// The system and the library the shortcuts come through.
    fn machine(&self) -> (KeyPlatform, KeyboardImplementation) {
        let through = if self.locked {
            KeyboardImplementation::Tauri
        } else {
            self.library
        };
        (self.platform, through)
    }

    /// `combo` as it is reported: the system's shortcuts know no side.
    fn comes_as(&self, combo: &str) -> String {
        if self.locked {
            widened(combo)
        } else {
            combo.to_string()
        }
    }

    fn layer_name(&self) -> String {
        let default = || DEFAULT_PROFILE_ID.to_string();
        self.layer.clone().unwrap_or_else(default)
    }

    /// The workflow whose keys apply (`profile_sync::keys_meant`).
    pub(super) fn kept(&mut self) -> Arc<Kept> {
        let layer = self.layer_name();
        if !self.fresh.contains_key(&layer) {
            let of = KeptWorkflows::default().of(&self.keys(), self.platform, self.library);
            self.fresh.insert(layer.clone(), of);
        }
        during_recording(self.followed.as_ref(), &layer, self.fresh[&layer].clone())
    }

    /// One pass of the shortcuts (`profile_sync::pass`).
    pub(super) fn sync(&mut self) {
        let kept = self.kept();
        let mut keys = self.keys();
        kept.values.apply_to(&mut keys);
        let standing = self.standing.clone();
        let starting = crate::start_keys::bindings_to_register(&keys.start_keys, &keys.hold_keys);
        let (platform, library) = self.machine();
        let kept = if self.locked {
            let mut known = self.through_system.iter();
            let made = known.find(|(of, _)| Arc::ptr_eq(of, &kept));
            let made = made.map(|(_, made)| made.clone());
            made.unwrap_or_else(|| {
                let made = KeptWorkflows::default().of(&keys, platform, library);
                self.through_system.push((kept, made.clone()));
                made
            })
        } else {
            kept
        };
        let wanted = registered_now(
            starting,
            &keys,
            self.recording,
            standing.circle_of(&kept),
            platform,
            library,
            &kept,
        );
        let wanted = if self.locked {
            with_held(
                &kept.values,
                &kept.made,
                wanted,
                &standing.held,
                platform,
                library,
            )
        } else {
            wanted
        };
        let wanted = keep_held(&self.registered, wanted, &standing.held);
        let mut taken: Vec<String> = Vec::new();
        let wanted: BTreeMap<_, _> = wanted
            .into_iter()
            .map(|(id, mut binding)| {
                if self.locked {
                    binding.current_binding = widened(&binding.current_binding);
                }
                (id, binding)
            })
            .filter(|(id, binding)| {
                let keys = &binding.current_binding;
                // A second one on the same keys is refused as already in use.
                let free = !self.locked || !taken.contains(keys);
                taken.push(keys.clone());
                free && key_registration(id, keys, platform, library).registers()
                    && library_takes(keys, library)
            })
            .collect();
        let keys_of = |of: &BTreeMap<String, ShortcutBinding>, id: &String| {
            of.get(id).map(|one| one.current_binding.clone())
        };
        let differs = |id: &&String| keys_of(&self.registered, id) != keys_of(&wanted, id);
        let off: Vec<String> = self.registered.keys().filter(differs).cloned().collect();
        let on: Vec<String> = wanted.keys().filter(differs).cloned().collect();
        if !off.is_empty() || !on.is_empty() {
            self.passes.push((off, on));
        }
        self.registered = wanted;
        for one in self.registered.values() {
            let twice = self
                .registered
                .values()
                .filter(|other| identical_press(&other.current_binding, &one.current_binding))
                .count();
            assert_eq!(twice, 1, "{} is registered twice", one.current_binding);
        }
    }
}

/// `keys` as the fallback asks the system for them while another app holds
/// the keys, and as they come then: either side
/// (`secure_input::plan_fallback_binding`).
fn widened(keys: &str) -> String {
    keys.replace("_left", "").replace("_right", "")
}

/// What follows a start whose microphone didn't open.
const REFUSED: &str = "didn't open";

/// [`App`] behind the lock the test reads it through.
pub(super) struct Shared(Arc<Mutex<App>>);

impl Shared {
    pub(super) fn app(&self) -> std::sync::MutexGuard<'_, App> {
        self.0.lock().unwrap()
    }
    fn did(&self, what: String) {
        self.app().did.push(what);
    }
    /// A start: whether the microphone opens.
    fn opens(&self, what: &str) -> bool {
        self.did(what.to_string());
        let opens = self.app().opens;
        if !opens {
            self.did(REFUSED.to_string());
        }
        opens
    }
}

impl EffectRunner for Shared {
    fn start(&mut self, _binding_id: &str, _hotkey: &str) -> bool {
        self.opens("start_recording")
    }
    fn start_instruction(&mut self, _binding_id: &str, _hotkey: &str) -> bool {
        self.opens("start_instruction")
    }
    fn begin_instruction(&mut self, _: &str, _: &str, _: Instant) -> bool {
        self.did("start_instruction".into());
        true
    }
    fn start_secret(&mut self, _binding_id: &str, _hotkey: &str) -> bool {
        self.opens("start_secret")
    }
    fn reveal(&mut self, _binding_id: &str) -> bool {
        self.did("reveal_recording".into());
        true
    }
    fn stop(&mut self, _binding_id: &str, _hotkey: &str, end: &EndChoice) {
        self.did(format!("stop_recording as {end:?}"));
    }
    fn discard(&mut self, _binding_id: &str) {
        self.did("discard_recording".into());
    }
    fn cancel(&mut self, cancelling: &Cancelling) {
        self.did(if cancelling.recording {
            "cancel the recording".into()
        } else {
            "cancel".into()
        });
    }
    fn phase(&mut self, _phase: RecordingPhase) {}
    fn phase_changed(&mut self, from: DictationPhase, to: DictationPhase) {
        if let Some(shown) = PhaseChange::between(from, to).recording_shown {
            let mut app = self.app();
            app.recording = shown;
            app.sync();
        }
    }
    fn roles(&mut self, binding_id: &str) -> Roles {
        let mut app = self.app();
        let (kept, keys) = (app.kept(), app.keys());
        crate::workflow::roles::roles(&kept, &keys, binding_id)
    }
    fn workflow(&mut self) -> Option<Arc<Kept>> {
        Some(self.app().kept())
    }
    fn workflow_layer(&mut self) -> Option<String> {
        Some(self.app().layer_name())
    }
    fn workflow_followed(&mut self, followed: Option<Followed>) {
        let mut app = self.app();
        if app.followed != followed {
            app.followed = followed;
            app.sync();
        }
    }
    fn stands(&mut self, standing: &Standing) {
        let mut app = self.app();
        app.standing = standing.clone();
        app.sync();
    }
}

/// A copy goes on by itself.
impl Clone for Shared {
    fn clone(&self) -> Self {
        Self(Arc::new(Mutex::new(self.app().clone())))
    }
}

/// A key down: its combination, since when, and the binding its press came
/// under, none where nothing of DanyWhere's heard it.
#[derive(Clone)]
struct Down {
    combo: String,
    since: u64,
    binding: Option<ShortcutBinding>,
}

/// The keyboard, the coordinator's thread and the app, on a clock of their
/// own; cloned, it goes on from where it is.
#[derive(Clone)]
pub(super) struct Desk {
    pub shared: Shared,
    pub state: CoordinatorState,
    reported: Reported,
    t0: Instant,
    pub now: u64,
    down: Vec<Down>,
    held_back: Option<String>,
    /// Whether a stopped recording is worked on until [`Desk::finish`].
    pub busy: bool,
    /// The keys that reached the app in front.
    pub reached: Vec<String>,
}

impl Desk {
    pub(super) fn new(
        settings: &AppSettings,
        platform: KeyPlatform,
        library: KeyboardImplementation,
    ) -> Self {
        let mut app = App {
            settings: settings.clone(),
            layer: None,
            platform,
            library,
            locked: false,
            fresh: BTreeMap::new(),
            through_system: Vec::new(),
            followed: None,
            standing: Standing::default(),
            registered: BTreeMap::new(),
            recording: false,
            opens: true,
            did: Vec::new(),
            passes: Vec::new(),
        };
        assert!(app.kept().runs, "the workflow runs");
        app.sync();
        Self {
            shared: Shared(Arc::new(Mutex::new(app))),
            state: CoordinatorState::new(),
            reported: Reported::default(),
            // Behind the real clock, which some steps still read.
            t0: Instant::now() - Duration::from_secs(1800),
            now: 0,
            down: Vec::new(),
            held_back: None,
            busy: false,
            reached: Vec::new(),
        }
    }

    /// [`Self::new`] on macOS while another app holds the keys.
    fn locked(settings: &AppSettings) -> Self {
        let library = KeyboardImplementation::HandyKeys;
        let desk = Self::new(settings, KeyPlatform::Macos, library);
        {
            let mut app = desk.shared.app();
            app.locked = true;
            app.registered.clear();
            app.sync();
        }
        desk
    }

    fn at(&self) -> Instant {
        self.t0 + Duration::from_millis(self.now)
    }

    fn take(&mut self, step: Step) {
        let mut runner = Shared(self.shared.0.clone());
        handle_step(&mut runner, &mut self.state, &mut self.reported, step);
        if !self.busy && self.state.stage == Stage::Processing {
            self.finish();
        }
    }

    pub(super) fn command(&mut self, command: Command) {
        self.take(Step::Command(command));
    }

    /// The dictation at work is done.
    pub(super) fn finish(&mut self) {
        let was = std::mem::replace(&mut self.busy, true);
        self.command(Command::ProcessingFinished);
        self.busy = was;
    }

    /// Time passes until `ms`, the coordinator's deadlines and the held-back
    /// press's hold time on the way.
    pub(super) fn until(&mut self, ms: u64) {
        loop {
            let held = self.held_back.as_ref().map(|combo| {
                let down = self.down.iter().find(|down| down.combo == *combo);
                down.expect("held back is down").since + HOLD_MS
            });
            let due = self.state.next_deadline().map(|(at, step)| {
                let at = at.saturating_duration_since(self.t0).as_millis() as u64;
                (at.max(self.now), step)
            });
            match (held, due) {
                (Some(at), due) if at <= ms && due.as_ref().is_none_or(|due| at <= due.0) => {
                    self.now = self.now.max(at);
                    let combo = self.held_back.take().expect("held back");
                    self.tap_through(&combo, TapThroughPhase::Held);
                }
                (_, Some((at, step))) if at <= ms => {
                    self.now = at;
                    self.take(step);
                }
                _ => break,
            }
        }
        self.now = self.now.max(ms);
    }

    fn binding_of(&self, combo: &str) -> Option<ShortcutBinding> {
        let down = self.down.iter().find(|down| down.combo == combo)?;
        down.binding.clone()
    }

    fn tap_through(&mut self, combo: &str, phase: TapThroughPhase) {
        let binding = self.binding_of(combo).expect("heard");
        self.command(Command::TapThrough {
            input: InputEvent {
                binding_id: binding.id,
                hotkey_string: combo.to_string(),
                is_pressed: phase == TapThroughPhase::Pressed,
                hold_threshold: Duration::ZERO,
                external: None,
                received_at: self.at(),
                roles: Roles::default(),
            },
            phase,
        });
        if phase == TapThroughPhase::Tapped {
            self.reached.push(combo.to_string());
        }
    }

    /// The edge of `binding`'s key, as `shortcut::handler` hands it on.
    fn edge(&mut self, binding: &ShortcutBinding, combo: &str, is_pressed: bool) {
        let received_at = self.at();
        let hold_threshold = Duration::from_millis(HOLD_MS);
        let key = self.shared.app().comes_as(combo);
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
            Command::Input(InputEvent {
                binding_id: binding.id.clone(),
                hotkey_string: key,
                is_pressed,
                hold_threshold,
                external: None,
                received_at,
                roles: Roles::default(),
            })
        };
        self.command(command);
    }

    pub(super) fn press(&mut self, combo: &str) {
        self.until(self.now + 40);
        // Another key hands a held-back press to the app in front.
        if let Some(back) = self.held_back.take() {
            self.tap_through(&back, TapThroughPhase::Tapped);
        }
        let binding = {
            let app = self.shared.app();
            let comes_as = app.comes_as(combo);
            let found = app
                .registered
                .values()
                .find(|binding| identical_press(&binding.current_binding, &comes_as));
            found.cloned()
        };
        self.down.push(Down {
            combo: combo.to_string(),
            since: self.now,
            binding: binding.clone(),
        });
        let Some(binding) = binding else {
            self.reached.push(combo.to_string());
            return;
        };
        let (platform, library) = self.shared.app().machine();
        let how = key_registration(&binding.id, &binding.current_binding, platform, library);
        if how == KeyRegistration::TapThrough && !self.state.phase().records_shown() {
            self.held_back = Some(combo.to_string());
            self.tap_through(combo, TapThroughPhase::Pressed);
        } else {
            self.edge(&binding, combo, true);
        }
    }

    pub(super) fn release(&mut self, combo: &str) {
        self.until(self.now + 5);
        let at = self
            .down
            .iter()
            .rposition(|down| down.combo == combo)
            .unwrap_or_else(|| panic!("{combo} isn't down"));
        let binding = self.binding_of(combo);
        if let Some(binding) = binding {
            // The library reports a release only of what is still registered.
            let (there, has_states) = {
                let mut app = self.shared.app();
                let has_states = app.kept().has_states();
                let now = app.registered.get(&binding.id);
                let is = |now: &ShortcutBinding| now.current_binding == binding.current_binding;
                (now.is_some_and(is), has_states)
            };
            // An end shortcut's press takes it off with the recording, as
            // ever where no key means anything between recordings.
            let ended = !has_states && !self.records();
            assert!(there || ended, "{combo} was taken off while down");
            if !there {
                self.down.remove(at);
                self.until(self.now + RELEASE_GRACE.as_millis() as u64 + 1);
                return;
            }
            let (platform, library) = self.shared.app().machine();
            let how = key_registration(&binding.id, &binding.current_binding, platform, library);
            if self.held_back.as_deref() == Some(combo) {
                self.held_back = None;
                self.tap_through(combo, TapThroughPhase::Tapped);
            } else if how == KeyRegistration::TapThrough
                && self.down[at].since + HOLD_MS <= self.now
            {
                self.tap_through(combo, TapThroughPhase::Released);
            } else {
                self.edge(&binding, combo, false);
            }
        }
        self.down.remove(at);
        self.until(self.now + RELEASE_GRACE.as_millis() as u64 + 1);
    }

    pub(super) fn tap(&mut self, combo: &str) {
        self.press(combo);
        self.release(combo);
    }

    /// Escape, which the app takes only during a recording.
    pub(super) fn escape(&mut self) {
        self.until(self.now + 40);
        if self.state.phase().records_shown() {
            self.command(Command::Cancel);
        } else {
            self.reached.push("escape".to_string());
        }
    }

    /// The command `name` from outside, as `signal_handle` sends it.
    pub(super) fn commanded(&mut self, name: &str) {
        self.until(self.now + 40);
        let kept = self.shared.app().kept();
        let toggle = crate::workflow::commands::toggle(&kept.made, name).expect("a toggle");
        let input = InputEvent {
            binding_id: toggle.binding_id,
            hotkey_string: name.to_string(),
            is_pressed: true,
            hold_threshold: Duration::ZERO,
            external: Some(toggle.end),
            received_at: self.at(),
            roles: Roles::default(),
        };
        self.command(Command::Input(input));
    }

    pub(super) fn profile(&mut self, layer: Option<&str>) {
        let mut app = self.shared.app();
        app.layer = layer.map(str::to_string);
        app.sync();
    }

    /// The settings are changed and stored.
    pub(super) fn change(&mut self, settings: AppSettings) {
        let mut app = self.shared.app();
        app.settings = settings;
        app.fresh.clear();
        app.through_system.clear();
        app.sync();
    }

    /// What happened since asked last.
    pub(super) fn did(&mut self) -> Vec<String> {
        std::mem::take(&mut self.shared.app().did)
    }

    /// The keys that reached the app in front since asked last.
    pub(super) fn reached(&mut self) -> Vec<String> {
        std::mem::take(&mut self.reached)
    }

    /// The circle without a recording the workflow whose keys apply is in,
    /// as the app reads it.
    pub(super) fn circle(&self) -> u32 {
        let mut app = self.shared.app();
        let kept = app.kept();
        app.standing.circle_of(&kept)
    }

    pub(super) fn records(&self) -> bool {
        self.state.recording_binding().is_some()
    }

    /// The combinations registered now.
    pub(super) fn keys(&self) -> Vec<String> {
        let app = self.shared.app();
        let mut keys: Vec<String> = app
            .registered
            .values()
            .map(|binding| binding.current_binding.clone())
            .collect();
        keys.sort();
        keys
    }

    pub(super) fn why(&self) -> Option<CircleChange> {
        self.shared.app().standing.why
    }
}

// ---- The workflows, built on the page ----------------------------------------

/// The factory's settings on `platform`, stored, with a second profile.
pub(super) fn factory(platform: KeyPlatform, library: KeyboardImplementation) -> AppSettings {
    let mut settings = crate::settings::get_default_settings_for(&facts(platform));
    settings.keyboard_implementation = library;
    settings.hold_threshold_ms = HOLD_MS;
    settings.default_values = Some(ProfileValues::from_settings(&settings));
    crate::profiles::ensure_profiles(&mut settings);
    stored::settle(&mut settings, platform, None);
    let work = crate::profiles::profile_for_test(&settings, WORK, "Work", |_| {});
    settings.profiles.push(work);
    stored::settle(&mut settings, platform, None);
    settings
}

/// `settings` with `edits` made on the page in `layer`, stored and read
/// again.
pub(super) fn edited(
    settings: &AppSettings,
    layer: &str,
    edits: Vec<Edit>,
    platform: KeyPlatform,
) -> AppSettings {
    let mut settings = settings.clone();
    stored::edit_layer(&mut settings, layer, &Edit::Several { edits }, platform)
        .unwrap_or_else(|refused| panic!("the page takes the boxes: {refused}"));
    stored::settle(&mut settings, platform, None);
    let file = serde_json::to_string(&settings).unwrap();
    let mut read: AppSettings = serde_json::from_str(&file).unwrap();
    stored::settle(&mut read, platform, None);
    read
}

pub(super) fn exits(settings: &AppSettings, platform: KeyPlatform) -> Vec<Exit> {
    let library = settings.keyboard_implementation;
    let kept = KeptWorkflows::default().of(settings, platform, library);
    kept.made.workflow.exits.clone()
}

/// The first key of rest whose tap leaves the recording running, and the
/// circle that tap leads to.
pub(super) struct Factory {
    pub key: String,
    /// The recording of a text that runs on.
    pub free: u32,
    /// The press that ends it.
    pub end: Exit,
}

pub(super) fn known(settings: &AppSettings, platform: KeyPlatform) -> Factory {
    use crate::workflow::run::{step, Event, Position};
    let library = settings.keyboard_implementation;
    let kept = KeptWorkflows::default().of(settings, platform, library);
    let workflow = &kept.made.workflow;
    let tapped = |key: &str| {
        let down = step(workflow, &Position::rest(), Event::Press(key), 0).position;
        step(workflow, &down, Event::Release(key), 1)
            .position
            .circle
    };
    let (key, free) = workflow
        .exits_from(REST)
        .filter(|exit| exit.on == On::Press && kept.made.origins.contains_key(&exit.id))
        .filter_map(|exit| exit.keys.clone())
        .map(|key| (key.clone(), tapped(&key)))
        .find(|(_, circle)| *circle != REST)
        .expect("a start that runs on");
    let end = workflow
        .exits_from(free)
        .find(|exit| exit.on == On::Press && exit.keys.as_ref() == Some(&key) && exit.to == REST)
        .expect("a press ends it")
        .clone();
    Factory { key, free, end }
}

pub(super) fn exit(from: Target, on: On, keys: &str, to: Target) -> Edit {
    Edit::AddExit {
        from,
        on,
        keys: Some(keys.to_string()),
        ms: None,
        to,
        steps: Vec::new(),
        like: None,
    }
}

pub(super) fn doing(edit: Edit, does: &[Action]) -> Edit {
    let Edit::AddExit {
        from,
        on,
        keys,
        ms,
        to,
        like,
        ..
    } = edit
    else {
        unreachable!()
    };
    Edit::AddExit {
        from,
        on,
        keys,
        ms,
        to,
        steps: does.iter().cloned().map(WorkflowStep::of).collect(),
        like,
    }
}

/// A box that ends a recording as `end` does.
pub(super) fn ending(from: Target, keys: &str, to: Target, end: &Exit) -> Edit {
    Edit::AddExit {
        from,
        on: On::Press,
        keys: Some(keys.to_string()),
        ms: None,
        to,
        steps: end.steps.clone(),
        like: Some(end.id.clone()),
    }
}

pub(super) const REST_: Target = Target::Circle(REST);
/// The circle a key switches to, and its recording.
pub(super) const TWO: Target = Target::New(1);
pub(super) const THREE: Target = Target::New(2);
pub(super) const SWITCH: &str = "ctrl+f9";

/// ⌃F9 leads to a circle and back; there `start` begins a dictation which
/// `end` ends, back in that circle.
pub(super) fn staying(known: &Factory, start: &str, end: &str) -> Vec<Edit> {
    vec![
        exit(REST_, On::Press, SWITCH, TWO),
        exit(TWO, On::Press, SWITCH, REST_),
        doing(
            exit(TWO, On::Press, start, THREE),
            &[Action::StartRecording],
        ),
        ending(THREE, end, TWO, &known.end),
    ]
}

/// Runs `check` on every system this one can change workflows of, with
/// every library.
pub(super) fn everywhere(check: impl Fn(KeyPlatform, KeyboardImplementation, &str)) {
    let systems = match crate::settings::system_platform() {
        KeyPlatform::Linux => vec![KeyPlatform::Linux],
        _ => SYSTEMS.to_vec(),
    };
    for platform in systems {
        for library in LIBRARIES {
            let name = format!("{} with {}", system_name(platform), library_name(library));
            check(platform, library, &name);
        }
    }
}

fn stopped(known: &Factory, settings: &AppSettings, platform: KeyPlatform) -> String {
    let library = settings.keyboard_implementation;
    let kept = KeptWorkflows::default().of(settings, platform, library);
    let Some(crate::workflow::Origin::Ends(end)) = kept.made.origins.get(&known.end.id) else {
        panic!("the end stands for an end");
    };
    format!("stop_recording as {end:?}")
}

const STARTS: &str = "start_recording";

// ---- What the card asks for --------------------------------------------------

#[test]
fn a_key_switches_and_switches_back_and_records_nothing() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = staying(&known, &known.key, &known.key);
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        let at_rest = desk.keys();
        assert!(at_rest.contains(&SWITCH.to_string()), "{name}: {at_rest:?}");
        desk.tap(SWITCH);
        let two = desk.circle();
        assert_ne!(two, REST, "{name}");
        assert_eq!(desk.why(), Some(CircleChange::Switched));
        // Exactly the keys of its boxes.
        let mut boxes = vec![SWITCH.to_string(), known.key.clone()];
        boxes.sort();
        assert_eq!(desk.keys(), boxes, "{name}");
        // It stays however long, and a key without a box is the app's.
        desk.until(desk.now + 3_600_000);
        desk.tap("ctrl+f7");
        assert_eq!(desk.reached(), ["ctrl+f7"], "{name}");
        assert_eq!(desk.circle(), two, "{name}");
        desk.tap(SWITCH);
        assert_eq!(desk.circle(), REST, "{name}");
        assert_eq!(desk.keys(), at_rest, "{name}");
        assert_eq!(desk.did(), Vec::<String>::new(), "{name}");
        assert_eq!(desk.state.follow.differed, 0, "{name}");
    });
}

#[test]
fn two_dictations_one_after_the_other_and_the_circle_stays() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = staying(&known, &known.key, &known.key);
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap(SWITCH);
        let two = desk.circle();
        for round in 0..3 {
            desk.tap(&known.key);
            assert!(desk.records(), "{name}, {round}");
            assert_eq!(desk.circle(), two, "{name}, {round}");
            desk.tap(&known.key);
            assert!(!desk.records(), "{name}, {round}");
            assert_eq!(desk.circle(), two, "{name}, {round}");
            let expected = [STARTS.to_string(), stopped(&known, &settings, platform)];
            assert_eq!(desk.did(), expected, "{name}, {round}");
        }
        assert_eq!(desk.state.follow.differed, 0, "{name}");
        desk.tap(SWITCH);
        assert_eq!(desk.circle(), REST, "{name}");
    });
}

/// The existing end box at rest led into another circle: the press ends the
/// recording there too.
#[test]
fn an_end_box_led_into_another_circle_still_ends_the_recording() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = vec![
            Edit::SetTarget {
                exit: known.end.id.clone(),
                to: TWO,
            },
            exit(TWO, On::Press, SWITCH, REST_),
        ];
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap(&known.key);
        desk.tap(&known.key);
        assert!(!desk.records(), "{name}");
        let expected = [STARTS.to_string(), stopped(&known, &settings, platform)];
        assert_eq!(desk.did(), expected, "{name}");
        assert_ne!(desk.circle(), REST, "{name}");
        assert_eq!(desk.why(), Some(CircleChange::Dictation), "{name}");
        assert_eq!(desk.keys(), [SWITCH], "{name}");
        desk.tap(SWITCH);
        assert_eq!(desk.circle(), REST, "{name}");
        assert_eq!(desk.state.follow.differed, 0, "{name}");
    });
}

/// ⌃F9, then a letter: a dictation in the branch there is, back at rest
/// after it. At rest the letter is the app's.
#[test]
fn a_letter_after_the_prefix_starts_and_at_rest_it_is_typed() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = vec![
            exit(REST_, On::Press, SWITCH, TWO),
            exit(TWO, On::Press, SWITCH, REST_),
            doing(
                exit(TWO, On::Press, "t", Target::Circle(known.free)),
                &[Action::StartRecording],
            ),
        ];
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap("t");
        assert_eq!(desk.reached(), ["t"], "{name}");
        desk.tap(SWITCH);
        desk.tap("t");
        assert!(desk.records(), "{name}");
        assert_eq!(desk.reached(), Vec::<String>::new(), "{name}");
        desk.tap(&known.key);
        let expected = [STARTS.to_string(), stopped(&known, &settings, platform)];
        assert_eq!(desk.did(), expected, "{name}");
        assert_eq!(desk.circle(), REST, "{name}");
        desk.tap("t");
        assert_eq!(desk.reached(), ["t"], "{name}");
        assert_eq!(desk.state.follow.differed, 0, "{name}");
    });
}

/// The same key starts a dictation at rest and a spoken instruction in the
/// other circle, twice.
#[test]
fn the_same_key_starts_an_instruction_in_another_circle() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let Some(spoken_end) = spoken_end(&settings, platform) else {
            panic!("{name}: no end of a spoken instruction");
        };
        let edits = vec![
            exit(REST_, On::Press, SWITCH, TWO),
            exit(TWO, On::Press, SWITCH, REST_),
            doing(
                exit(TWO, On::Press, &known.key, THREE),
                &[Action::StartInstruction],
            ),
            ending(THREE, &known.key, TWO, &spoken_end),
        ];
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap(&known.key);
        desk.tap(&known.key);
        assert_eq!(desk.did()[0], STARTS, "{name}");
        desk.tap(SWITCH);
        let two = desk.circle();
        for _ in 0..2 {
            desk.tap(&known.key);
            assert!(matches!(desk.state.stage, Stage::Instruction(_)), "{name}");
            desk.tap(&known.key);
            let did = desk.did();
            assert_eq!(did[0], "start_instruction", "{name}");
            assert!(did[1].starts_with("stop_recording"), "{name}: {did:?}");
            assert_eq!(did.len(), 2, "{name}: {did:?}");
            assert_eq!(desk.circle(), two, "{name}");
        }
        assert_eq!(desk.state.follow.differed, 0, "{name}");
    });
}

/// A press that ends a recording of a spoken instruction in the factory's
/// workflow.
fn spoken_end(settings: &AppSettings, platform: KeyPlatform) -> Option<Exit> {
    let library = settings.keyboard_implementation;
    let kept = KeptWorkflows::default().of(settings, platform, library);
    let phases = crate::workflow::phases_of(&kept.made.workflow);
    kept.made
        .workflow
        .exits
        .iter()
        .find(|exit| {
            phases.get(&exit.from) == Some(&crate::workflow::Phase::Instruction)
                && exit.on == On::Press
                && exit.to == REST
        })
        .cloned()
}

/// Down it switches, up it switches back; what is dictated meanwhile starts
/// from the circle.
#[test]
fn a_circle_only_while_the_key_is_held() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = vec![
            exit(REST_, On::Press, SWITCH, TWO),
            exit(TWO, On::Release, SWITCH, REST_),
            doing(
                exit(TWO, On::Press, "ctrl+f8", Target::Circle(known.free)),
                &[Action::StartRecording],
            ),
        ];
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.press(SWITCH);
        assert_ne!(desk.circle(), REST, "{name}");
        desk.until(desk.now + 5_000);
        desk.release(SWITCH);
        assert_eq!(desk.circle(), REST, "{name}");
        assert_eq!(desk.did(), Vec::<String>::new(), "{name}");
        desk.press(SWITCH);
        desk.tap("ctrl+f8");
        assert!(desk.records(), "{name}");
        // Let go of while it records, then cancelled: the circle it came
        // from lasts only while the key is down.
        desk.release(SWITCH);
        desk.escape();
        assert!(!desk.records(), "{name}");
        assert_eq!(desk.circle(), REST, "{name}");
        assert_eq!(desk.state.follow.differed, 0, "{name}");
    });
}

/// Escape leads back to the circle the recording came from; without a
/// recording it is the app's. A microphone that doesn't open does the same.
#[test]
fn escape_and_a_microphone_that_doesnt_open_lead_back_to_the_circle() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = staying(&known, "ctrl+f8", &known.key);
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap(SWITCH);
        let two = desk.circle();
        desk.escape();
        assert_eq!(desk.reached(), ["escape"], "{name}");
        assert_eq!(desk.circle(), two, "{name}");
        desk.tap("ctrl+f8");
        desk.escape();
        assert_eq!(desk.did(), [STARTS, "cancel the recording"], "{name}");
        assert_eq!(desk.circle(), two, "{name}");
        desk.shared.app().opens = false;
        desk.tap("ctrl+f8");
        assert_eq!(desk.did(), [STARTS, REFUSED], "{name}");
        assert!(!desk.records(), "{name}");
        assert_eq!(desk.circle(), two, "{name}");
        desk.shared.app().opens = true;
        desk.tap("ctrl+f8");
        assert!(desk.records(), "{name}");
        desk.tap(&known.key);
        assert_eq!(desk.circle(), two, "{name}");
    });
}

/// A start begins at rest; a changed workflow does, too.
#[test]
fn a_restart_and_a_changed_workflow_begin_at_rest() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = staying(&known, &known.key, &known.key);
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap(SWITCH);
        assert_ne!(desk.circle(), REST, "{name}");
        let again = Desk::new(&settings, platform, library);
        assert_eq!(again.circle(), REST, "{name}");
        let more = vec![Edit::SetHoldMs { ms: 700 }];
        desk.change(edited(&settings, DEFAULT_PROFILE_ID, more, platform));
        assert_eq!(desk.circle(), REST, "{name}");
        assert_eq!(desk.keys(), again.keys(), "{name}");
        desk.tap(&known.key);
        assert_eq!(desk.did(), [STARTS], "{name}");
    });
}

/// A profile with a workflow of its own keeps its circle while another's
/// keys apply; one that follows the same workflow shares it.
#[test]
fn each_workflow_keeps_its_circle_while_another_profile_applies() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = staying(&known, &known.key, &known.key);
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        // It follows the defaults' workflow.
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap(SWITCH);
        let two = desk.circle();
        desk.profile(Some(WORK));
        assert_eq!(desk.circle(), two, "{name}: shared");
        // One of its own begins at rest, and each stays where it is.
        let own = vec![Edit::SetHoldMs { ms: 700 }];
        desk.change(edited(&settings, WORK, own, platform));
        assert_eq!(desk.circle(), REST, "{name}: its own");
        desk.tap(&known.key);
        desk.tap(&known.key);
        assert_eq!(desk.circle(), REST, "{name}: its own after a dictation");
        desk.profile(None);
        assert_eq!(desk.circle(), two, "{name}: back");
        desk.did();
        desk.tap(&known.key);
        desk.tap(&known.key);
        assert_eq!(desk.did().len(), 2, "{name}");
        assert_eq!(desk.circle(), two, "{name}: back after a dictation");
        desk.tap(SWITCH);
        desk.profile(Some(WORK));
        desk.tap(SWITCH);
        desk.profile(None);
        assert_eq!(desk.circle(), REST, "{name}");
        desk.profile(Some(WORK));
        assert_ne!(desk.circle(), REST, "{name}");
    });
}

/// The key that switched is down while the shortcuts change, also over a
/// change of the profile: its release comes, and it is let go of then.
#[test]
fn the_switching_key_stays_registered_until_it_goes_up() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        // No box waits for it in the circle it leads to.
        let edits = vec![
            exit(REST_, On::Press, SWITCH, TWO),
            exit(TWO, On::Press, "ctrl+f8", REST_),
        ];
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let own = vec![Edit::SetHoldMs { ms: 700 }];
        let mut settings = edited(&settings, WORK, own, platform);
        settings.hold_threshold_ms = HOLD_MS;
        let mut desk = Desk::new(&settings, platform, library);
        desk.press(SWITCH);
        assert_eq!(desk.keys(), ["ctrl+f8", SWITCH], "{name}");
        desk.release(SWITCH);
        assert_eq!(desk.keys(), ["ctrl+f8"], "{name}");
        desk.tap("ctrl+f8");
        desk.press(SWITCH);
        desk.profile(Some(WORK));
        desk.release(SWITCH);
        desk.profile(None);
        assert_eq!(desk.keys(), ["ctrl+f8"], "{name}");
        desk.tap("ctrl+f8");
        desk.tap(SWITCH);
        assert_eq!(desk.keys(), ["ctrl+f8"], "{name}: pressed anew");
        let _ = &known;
    });
}

/// While a dictation is worked on: the switch works at once, a start is
/// remembered and means what it means in the circle it was pressed in, and
/// nothing else is taken until then.
#[test]
fn keys_while_a_dictation_is_worked_on() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = staying(&known, "ctrl+f8", &known.key);
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.busy = true;
        desk.tap(&known.key);
        desk.tap(&known.key);
        let stop = stopped(&known, &settings, platform);
        assert_eq!(desk.did(), [STARTS.to_string(), stop.clone()], "{name}");
        desk.tap(SWITCH);
        let two = desk.circle();
        assert_ne!(two, REST, "{name}: at once");
        desk.tap(SWITCH);
        assert_eq!(desk.circle(), REST, "{name}");
        desk.tap(SWITCH);
        desk.tap("ctrl+f8");
        desk.tap(SWITCH);
        assert_eq!(desk.circle(), two, "{name}: one is remembered");
        assert_eq!(desk.did(), Vec::<String>::new(), "{name}");
        desk.finish();
        assert_eq!(desk.did(), [STARTS], "{name}");
        assert!(desk.records(), "{name}");
        desk.tap(&known.key);
        assert_eq!(desk.did(), [stop], "{name}");
        assert_eq!(desk.circle(), two, "{name}: back where it began");
        desk.finish();
        assert_eq!(desk.state.follow.differed, 0, "{name}");
    });
}

/// A key remembered at rest goes through the workflow too, so its end leads
/// where it is drawn.
#[test]
fn a_start_remembered_at_rest_ends_where_its_box_leads() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = vec![
            Edit::SetTarget {
                exit: known.end.id.clone(),
                to: TWO,
            },
            exit(TWO, On::Press, SWITCH, REST_),
        ];
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.busy = true;
        desk.tap(&known.key);
        desk.tap(&known.key);
        desk.tap(SWITCH);
        assert_eq!(desk.circle(), REST, "{name}");
        desk.tap(&known.key);
        desk.did();
        desk.finish();
        assert_eq!(desk.did(), [STARTS], "{name}");
        desk.tap(&known.key);
        assert_eq!(desk.did(), [stopped(&known, &settings, platform)], "{name}");
        assert_ne!(desk.circle(), REST, "{name}");
        assert_eq!(desk.state.follow.differed, 0, "{name}");
    });
}

/// A command from outside does in the circle what is drawn there: nothing
/// where no box waits for it, and it ends every recording, back in the
/// circle that one came from.
#[test]
fn a_command_from_outside_does_what_is_drawn_in_the_circle() {
    everywhere(|platform, library, name| {
        let toggle = crate::workflow::TOGGLE;
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = staying(&known, "ctrl+f8", &known.key);
        let without = edited(&settings, DEFAULT_PROFILE_ID, edits.clone(), platform);
        let mut desk = Desk::new(&without, platform, library);
        desk.tap(SWITCH);
        let two = desk.circle();
        desk.commanded(toggle);
        assert_eq!(desk.did(), Vec::<String>::new(), "{name}: not drawn there");
        assert_eq!(desk.circle(), two, "{name}");
        desk.tap("ctrl+f8");
        desk.commanded(toggle);
        assert!(!desk.records(), "{name}: it ends");
        assert_eq!(desk.did().len(), 2, "{name}");
        assert_eq!(desk.circle(), two, "{name}");
        // Drawn there it starts, and at rest it does as ever.
        let mut edits = edits;
        edits.push(Edit::AddExit {
            from: TWO,
            on: On::Command,
            keys: Some(toggle.to_string()),
            ms: None,
            to: THREE,
            steps: vec![WorkflowStep::of(Action::StartRecording)],
            like: None,
        });
        let with = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&with, platform, library);
        desk.commanded(toggle);
        desk.commanded(toggle);
        assert_eq!(desk.did().len(), 2, "{name}: at rest");
        assert_eq!(desk.circle(), REST, "{name}");
        desk.tap(SWITCH);
        for _ in 0..2 {
            desk.commanded(toggle);
            assert!(desk.records(), "{name}");
            desk.commanded(toggle);
            assert!(!desk.records(), "{name}");
            assert_eq!(desk.did().len(), 2, "{name}");
            assert_eq!(desk.circle(), two, "{name}");
        }
    });
}

/// "Back to rest" from the tray or the window: at once, not while a
/// recording runs.
#[test]
fn back_to_rest_from_the_window() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = staying(&known, "ctrl+f8", &known.key);
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        let at_rest = desk.keys();
        desk.tap(SWITCH);
        let two = desk.circle();
        desk.tap("ctrl+f8");
        desk.command(Command::ToRest);
        assert!(desk.records(), "{name}");
        desk.tap(&known.key);
        assert_eq!(desk.circle(), two, "{name}");
        desk.command(Command::ToRest);
        assert_eq!(desk.circle(), REST, "{name}");
        assert_eq!(desk.why(), Some(CircleChange::ToRest), "{name}");
        assert_eq!(desk.keys(), at_rest, "{name}");
    });
}

/// An end on a key only the new branch has: it ends there on every system,
/// on Linux too, and nowhere else.
#[test]
fn an_end_on_a_key_of_its_own_ends_where_it_is_drawn() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = staying(&known, "ctrl+f8", "ctrl+f7");
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap(SWITCH);
        desk.tap("ctrl+f8");
        desk.did();
        desk.tap("ctrl+f7");
        assert!(!desk.records(), "{name}");
        assert_eq!(desk.reached(), Vec::<String>::new(), "{name}");
        assert_eq!(desk.did(), [stopped(&known, &settings, platform)], "{name}");
        // In a dictation from rest the key ends nothing.
        desk.tap(SWITCH);
        desk.tap(&known.key);
        desk.tap("ctrl+f7");
        assert!(desk.records(), "{name}");
    });
}

/// The keyboards of `settings`: free, and on macOS with handy-keys also
/// while another app holds the keys.
fn keyboards(
    settings: &AppSettings,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Vec<(&'static str, Desk)> {
    let mut desks = vec![("free", Desk::new(settings, platform, library))];
    if (platform, library) == (KeyPlatform::Macos, KeyboardImplementation::HandyKeys) {
        desks.push(("locked", Desk::locked(settings)));
    }
    desks
}

/// The page's way to a new branch from rest, "a new box into a new circle"
/// whose recording another key ends as an end there is does: the new key
/// ends it, and the end it is like keeps its own key. On Linux, which
/// registers no key only for a recording in a workflow without other
/// circles, the new key is the app's and its box grey.
#[test]
fn a_new_circle_ends_by_a_key_of_its_own() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        for (start, by) in [
            ("ctrl+f11", "ctrl+f11"),
            ("ctrl+f11", "ctrl+f12"),
            ("f9", "f10"),
        ] {
            let edits = vec![
                doing(
                    exit(REST_, On::Press, start, TWO),
                    &[Action::StartRecording],
                ),
                ending(TWO, by, REST_, &known.end),
            ];
            let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
            let stop = stopped(&known, &settings, platform);
            for (keys, mut desk) in keyboards(&settings, platform, library) {
                let what = format!("{name}, {keys}: {start}, {by}");
                desk.tap(start);
                if !desk.records() {
                    // Where rest asks for a modifier, F9 alone is no key.
                    let (platform, library) = desk.shared.app().machine();
                    let id = crate::workflow::decide::binding_of_exit("x");
                    let how = key_registration(&id, start, platform, library);
                    assert!(!how.registers(), "{what}");
                    assert_eq!(desk.reached(), [start], "{what}");
                    continue;
                }
                desk.tap(by);
                if platform == KeyPlatform::Linux && by != start {
                    assert!(desk.records(), "{what}");
                    assert_eq!(desk.reached(), [by], "{what}");
                    continue;
                }
                assert_eq!(desk.did(), [STARTS.to_string(), stop.clone()], "{what}");
                assert_eq!(desk.reached(), Vec::<String>::new(), "{what}");
                // The end it is like, in its own branch, and the new key
                // does nothing there.
                desk.tap(&known.key);
                if by != start {
                    desk.tap(by);
                    assert!(desk.records(), "{what}");
                }
                desk.tap(&known.key);
                assert_eq!(desk.did(), [STARTS.to_string(), stop.clone()], "{what}");
                assert_eq!(desk.state.follow.differed, 0, "{what}");
            }
        }
    });
}

/// Another app holds the keys: the circle, its keys and the way back work
/// through the system's shortcuts too.
#[test]
fn a_circle_works_while_another_app_holds_the_keys() {
    if crate::settings::system_platform() == KeyPlatform::Linux {
        return;
    }
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let settings = factory(platform, library);
    let known = known(&settings, platform);
    let edits = staying(&known, "ctrl+f8", "ctrl+f7");
    let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
    let mut desk = Desk::locked(&settings);
    desk.tap(SWITCH);
    let two = desk.circle();
    assert_ne!(two, REST);
    assert_eq!(desk.keys(), ["ctrl+f8", SWITCH]);
    for _ in 0..2 {
        desk.tap("ctrl+f8");
        desk.tap("ctrl+f7");
        let stop = stopped(&known, &settings, platform);
        assert_eq!(desk.did(), [STARTS.to_string(), stop]);
        assert_eq!(desk.circle(), two);
    }
    desk.tap(SWITCH);
    assert_eq!(desk.circle(), REST);
}

/// The same with a key named with its side, which the system's shortcuts
/// report without: down while the shortcuts change, it stays until it goes
/// up, and it leads there and back.
#[test]
fn a_key_with_its_side_switches_while_another_app_holds_the_keys() {
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    if crate::settings::system_platform() == KeyPlatform::Linux {
        return;
    }
    const LEFT: &str = "ctrl_left+f9";
    let settings = factory(platform, library);
    let known = known(&settings, platform);
    let edits = vec![
        exit(REST_, On::Press, LEFT, TWO),
        exit(TWO, On::Press, "ctrl_right+f8", REST_),
        doing(exit(TWO, On::Press, LEFT, THREE), &[Action::StartRecording]),
        ending(THREE, "ctrl_left+f7", TWO, &known.end),
    ];
    let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
    for mut desk in [
        Desk::locked(&settings),
        Desk::new(&settings, platform, library),
    ] {
        let as_registered = |desk: &Desk, keys: &str| desk.shared.app().comes_as(keys);
        desk.press(LEFT);
        let mut both = [LEFT, "ctrl_right+f8"].map(|keys| as_registered(&desk, keys));
        both.sort();
        assert_eq!(desk.keys(), both);
        desk.release(LEFT);
        let two = desk.circle();
        assert_ne!(two, REST);
        for _ in 0..2 {
            desk.tap(LEFT);
            assert!(desk.records());
            desk.tap("ctrl_left+f7");
            assert!(!desk.records());
            assert_eq!(desk.circle(), two);
        }
        assert_eq!(desk.did().len(), 4);
        // No box at rest waits for this one: it stays until it is up.
        let back = as_registered(&desk, "ctrl_right+f8");
        desk.press("ctrl_right+f8");
        assert_eq!(desk.circle(), REST);
        assert!(desk.keys().contains(&back));
        desk.release("ctrl_right+f8");
        assert!(!desk.keys().contains(&back));
    }
}

/// A key drawn for either side in one circle and for one side in another:
/// for the system's shortcuts it is one key, and each tap leads on once.
#[test]
fn a_key_of_either_side_and_of_one_side_is_one_key_while_another_app_holds_the_keys() {
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    if crate::settings::system_platform() == KeyPlatform::Linux {
        return;
    }
    let names = ["ctrl+f9", "ctrl_left+f9", "ctrl_right+f9"];
    let settings = factory(platform, library);
    for first in names {
        for second in names {
            for third in names {
                let edits = vec![
                    exit(REST_, On::Press, first, TWO),
                    exit(TWO, On::Press, second, THREE),
                    exit(THREE, On::Press, third, REST_),
                ];
                let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
                let what = format!("{first}, {second}, {third}");
                let mut desk = Desk::locked(&settings);
                let mut been = Vec::new();
                for _ in 0..6 {
                    desk.tap("ctrl_left+f9");
                    been.push(desk.circle());
                }
                assert_eq!(been[2], REST, "{what}: {been:?}");
                assert_eq!(been[..3], been[3..], "{what}");
                assert!(been[0] != REST && been[1] != REST, "{what}: {been:?}");
                assert_ne!(been[0], been[1], "{what}");
                assert_eq!(desk.reached(), Vec::<String>::new(), "{what}");
            }
        }
    }
    // The same with a recording between two taps.
    let known = known(&settings, platform);
    for first in names {
        for second in names {
            for third in names {
                let edits = vec![
                    exit(REST_, On::Press, first, TWO),
                    doing(
                        exit(TWO, On::Press, second, THREE),
                        &[Action::StartRecording],
                    ),
                    ending(THREE, third, TWO, &known.end),
                    exit(TWO, On::Press, "ctrl+f6", REST_),
                ];
                let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
                let what = format!("{first}, {second}, recording, {third}");
                let mut desk = Desk::locked(&settings);
                desk.tap("ctrl_left+f9");
                let two = desk.circle();
                assert_ne!(two, REST, "{what}");
                for round in 0..2 {
                    desk.tap("ctrl_left+f9");
                    assert!(desk.records(), "{what}, {round}");
                    desk.tap("ctrl_left+f9");
                    assert!(!desk.records(), "{what}, {round}");
                    assert_eq!(desk.circle(), two, "{what}, {round}");
                }
                assert_eq!(desk.did().len(), 4, "{what}");
                assert_eq!(desk.reached(), Vec::<String>::new(), "{what}");
            }
        }
    }
}

/// A hold time in a circle without a recording passes by itself.
#[test]
fn a_hold_time_leads_on_from_a_circle_without_a_recording() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let edits = vec![
            exit(REST_, On::Press, SWITCH, TWO),
            exit(TWO, On::Release, SWITCH, REST_),
            exit(TWO, On::Time, SWITCH, THREE),
            exit(THREE, On::Press, SWITCH, REST_),
        ];
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap(SWITCH);
        assert_eq!(desk.circle(), REST, "{name}: a tap");
        desk.press(SWITCH);
        let two = desk.circle();
        desk.until(desk.now + HOLD_MS + 1);
        let three = desk.circle();
        assert!(three != two && three != REST, "{name}: {two} {three}");
        desk.release(SWITCH);
        assert_eq!(desk.circle(), three, "{name}");
        desk.tap(SWITCH);
        assert_eq!(desk.circle(), REST, "{name}");
    });
}

// ---- The whole picture --------------------------------------------------------

/// Plays every box of the picture of `settings` in every state it draws, as
/// `workflow_taken_down::played` does for a workflow without such circles:
/// it does what it says and leads where it leads, a grey one does nothing
/// and its key reaches the app in front. The boxes played, the grey ones
/// among them, and each difference.
fn played(
    settings: &AppSettings,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> (usize, usize, Vec<String>) {
    use super::workflow_taken_down::{leads_to, named, says, ANOTHER_KEY};
    use crate::workflow::diagram::{WorkflowMoves, WorkflowTransition};
    let view = crate::workflow::view::view(
        settings,
        &crate::profile_layers::Scope::Defaults,
        platform,
        false,
    )
    .expect("the page shows it");
    let diagram = &view.diagram;
    let grey = |one: &WorkflowTransition| {
        one.on == WorkflowMoves::Press
            && one
                .exit
                .as_ref()
                .is_some_and(|exit| view.unregistered.contains(exit))
    };
    let start = Desk::new(settings, platform, library);
    let kept = start.shared.app().kept();
    let (mut boxes, mut greys, mut wrong) = (0, 0, Vec::new());
    let mut reached: BTreeMap<u32, Desk> = BTreeMap::from([(0, start)]);
    let mut queue = std::collections::VecDeque::from([0u32]);
    while let Some(state) = queue.pop_front() {
        let mut here = reached[&state].clone();
        // A key still down that a circle without a recording doesn't wait
        // for isn't drawn; let go of, it changes nothing.
        let drawn = &diagram.states[state as usize].held;
        let down: Vec<String> = here.down.iter().map(|down| down.combo.clone()).collect();
        for combo in down.iter().filter(|combo| !drawn.contains(combo)) {
            let (circle, records) = (here.circle(), here.records());
            here.release(combo);
            if (here.circle(), here.records()) != (circle, records) || !here.did().is_empty() {
                wrong.push(format!(
                    "letting go of {combo} in circle {circle} isn't drawn"
                ));
            }
        }
        let (records, shown) = (here.records(), here.state.phase().records_shown());
        for one in diagram.transitions.iter().filter(|one| one.from == state) {
            let name = named(diagram, one);
            let mut desk = here.clone();
            desk.did();
            desk.reached();
            match one.on {
                WorkflowMoves::Press if one.keys == crate::workflow::OTHER_KEY => {
                    desk.press(ANOTHER_KEY)
                }
                WorkflowMoves::Press => desk.press(&one.keys),
                WorkflowMoves::Release => desk.release(&one.keys),
                WorkflowMoves::Time => {
                    let down = desk.down.iter().find(|down| down.combo == one.keys);
                    let since = down.unwrap_or_else(|| panic!("{name}: not down")).since;
                    desk.until(since + HOLD_MS);
                }
            }
            boxes += 1;
            let did = desk.did();
            if grey(one) {
                greys += 1;
                if !did.is_empty() || !desk.reached().contains(&one.keys) {
                    wrong.push(format!("{name} is grey, but did {did:?}"));
                }
                continue;
            }
            let mut says = says(one, &kept);
            says.retain(|what| what != "pass_key");
            let leads = leads_to(one, (records, shown));
            let is = (desk.records(), desk.state.phase().records_shown());
            let to = one.to.unwrap_or(0);
            let circle = diagram.states[to as usize].circle;
            let stands = desk.circle();
            if did != says || is != leads || !leads.0 && stands != circle {
                wrong.push(format!(
                    "{name} says {says:?} and leads to circle {circle}, a recording {leads:?}, \
                     but did {did:?}, in circle {stands}, {is:?}"
                ));
                continue;
            }
            if let std::collections::btree_map::Entry::Vacant(entry) = reached.entry(to) {
                entry.insert(desk);
                queue.push_back(to);
            }
        }
    }
    (boxes, greys, wrong)
}

/// Workflows with circles beside rest, each by its name.
fn pictures(platform: KeyPlatform, library: KeyboardImplementation) -> Vec<(String, AppSettings)> {
    let settings = factory(platform, library);
    let known = known(&settings, platform);
    let free = Target::Circle(known.free);
    let spoken = spoken_end(&settings, platform).expect("an end of an instruction");
    let there = |back: On| {
        vec![
            exit(REST_, On::Press, SWITCH, TWO),
            exit(TWO, back, SWITCH, REST_),
        ]
    };
    let with = |mut edits: Vec<Edit>, more: Vec<Edit>| {
        edits.extend(more);
        edits
    };
    let start =
        |keys: &str, to: Target| doing(exit(TWO, On::Press, keys, to), &[Action::StartRecording]);
    let instruct = doing(
        exit(TWO, On::Press, &known.key, THREE),
        &[Action::StartInstruction],
    );
    let held_only = vec![
        doing(
            exit(TWO, On::Press, "ctrl+f8", THREE),
            &[Action::StartRecording],
        ),
        Edit::AddExit {
            from: THREE,
            on: On::Release,
            keys: Some("ctrl+f8".to_string()),
            ms: None,
            to: TWO,
            steps: known.end.steps.clone(),
            like: Some(known.end.id.clone()),
        },
    ];
    let mut all = vec![
        ("switches only".to_string(), there(On::Press)),
        ("stays".to_string(), staying(&known, &known.key, &known.key)),
        (
            "stays, an instruction".to_string(),
            with(
                there(On::Press),
                vec![instruct, ending(THREE, &known.key, TWO, &spoken)],
            ),
        ),
        (
            "an end led into another circle".to_string(),
            vec![
                Edit::SetTarget {
                    exit: known.end.id.clone(),
                    to: TWO,
                },
                exit(TWO, On::Press, SWITCH, REST_),
            ],
        ),
        (
            "a new circle with an end of its own key".to_string(),
            vec![
                doing(
                    exit(REST_, On::Press, "ctrl+f11", TWO),
                    &[Action::StartRecording],
                ),
                ending(TWO, "ctrl+f12", REST_, &known.end),
            ],
        ),
        (
            "every end let go of led into another circle".to_string(),
            exits(&settings, platform)
                .iter()
                .filter(|exit| {
                    exit.on == On::Release
                        && exit.to == REST
                        && exit
                            .steps
                            .iter()
                            .any(|step| step.action == Action::StopRecording)
                })
                .map(|exit| Edit::SetTarget {
                    exit: exit.id.clone(),
                    to: TWO,
                })
                .chain([exit(TWO, On::Press, SWITCH, REST_)])
                .collect(),
        ),
        (
            "a prefix".to_string(),
            with(there(On::Press), vec![start("t", free)]),
        ),
        (
            "a prefix, and no start at rest".to_string(),
            with(
                there(On::Press),
                exits(&settings, platform)
                    .iter()
                    .filter(|exit| exit.from == REST && exit.on == On::Press)
                    .map(|exit| Edit::RemoveExit {
                        exit: exit.id.clone(),
                    })
                    .chain([
                        start("t", THREE),
                        ending(THREE, &known.key, REST_, &known.end),
                    ])
                    .collect(),
            ),
        ),
        (
            "a prefix into the branch there is, without its key at rest".to_string(),
            with(
                there(On::Press),
                exits(&settings, platform)
                    .iter()
                    .filter(|exit| {
                        exit.from == REST
                            && exit.on == On::Press
                            && exit.keys.as_ref() == Some(&known.key)
                    })
                    .map(|exit| Edit::RemoveExit {
                        exit: exit.id.clone(),
                    })
                    .chain([start("t", free)])
                    .collect(),
            ),
        ),
        (
            "while held".to_string(),
            with(there(On::Release), vec![start("ctrl+f8", free)]),
        ),
        (
            "an end of its own key".to_string(),
            staying(&known, "ctrl+f8", "ctrl+f7"),
        ),
        (
            "a dictation while held".to_string(),
            with(there(On::Press), held_only),
        ),
        (
            "two circles, one key".to_string(),
            vec![
                exit(REST_, On::Press, SWITCH, TWO),
                exit(TWO, On::Press, SWITCH, THREE),
                exit(THREE, On::Press, SWITCH, REST_),
                doing(exit(THREE, On::Press, "e", free), &[Action::StartRecording]),
            ],
        ),
    ];
    all.drain(..)
        .map(|(name, edits)| (name, edited(&settings, DEFAULT_PROFILE_ID, edits, platform)))
        .collect()
}

#[test]
fn every_box_of_the_picture_does_what_it_says_in_every_circle() {
    let count = std::cell::Cell::new((0, 0));
    let wrong = std::cell::RefCell::new(Vec::new());
    everywhere(|platform, library, name| {
        for (case, settings) in pictures(platform, library) {
            let (boxes, grey, differs) = played(&settings, platform, library);
            count.set((count.get().0 + boxes, count.get().1 + grey));
            wrong.borrow_mut().extend(
                differs
                    .into_iter()
                    .map(|one| format!("{case} on {name}: {one}")),
            );
        }
    });
    eprintln!("{:?} boxes and grey ones", count.get());
    super::workflow_taken_down::none_wrong("the picture", count.get().0, &wrong.borrow());
}

// ---- Any order of keys ---------------------------------------------------------

/// Whether a press and a release of one of the registered keys ends the
/// recording that runs, or of one after another: no recording is left that
/// no key ends.
pub(super) fn a_key_ends_it(desk: &Desk) -> bool {
    let mut desk = desk.clone();
    desk.busy = false;
    let down: Vec<String> = desk.down.iter().map(|down| down.combo.clone()).collect();
    for combo in down {
        desk.release(&combo);
    }
    desk.until(desk.now + 2 * HOLD_MS);
    let mut open = vec![desk];
    for _ in 0..2 {
        let mut next = Vec::new();
        for desk in open {
            if !desk.records() {
                return true;
            }
            for combo in desk.keys() {
                let mut desk = desk.clone();
                desk.tap(&combo);
                if !desk.records() {
                    return true;
                }
                next.push(desk);
            }
        }
        open = next;
    }
    false
}

/// Whether each recording that opened ended once, before the next.
fn begins_and_ends(did: &[String], what: &str) {
    let mut open = false;
    for (at, one) in did.iter().enumerate() {
        match one.as_str() {
            // The cut of a recording to its instruction.
            "start_instruction" if open => {}
            "start_recording" | "start_instruction" | "start_secret" => {
                assert!(!open, "{what}: {did:?}, {at}");
                open = did.get(at + 1).map(String::as_str) != Some(REFUSED);
            }
            "cancel the recording" | "discard_recording" => {
                assert!(open, "{what}: {did:?}, {at}");
                open = false;
            }
            stop if stop.starts_with("stop_recording") => {
                assert!(open, "{what}: {did:?}, {at}");
                open = false;
            }
            _ => {}
        }
    }
    assert!(!open, "{what}: {did:?}");
}

/// Keys pressed, held and let go of in any order, with changes of the
/// profile, Escape, a microphone that doesn't open and dictations still
/// worked on between: every recording that began ends once, some key ends
/// each at any moment, no key is taken off while it is down or there twice
/// ([`App::sync`], [`Desk::release`]), and once every key is up exactly the
/// keys of the circle are registered.
#[test]
fn no_order_of_the_keys_leaves_a_recording_without_an_end() {
    any_order_of_the_keys(2);
}

/// The same, many more of them.
#[test]
#[ignore = "long: run on purpose, with --ignored"]
fn no_order_of_the_keys_leaves_a_recording_without_an_end_at_length() {
    any_order_of_the_keys(60);
}

/// `rounds` orders of forty steps for each workflow, system and library.
fn any_order_of_the_keys(rounds: usize) {
    use crate::workflow::tests::random_lists::Numbers;
    everywhere(|platform, library, name| {
        let mut numbers = Numbers(0x5eed_2026_1224 ^ platform as u64);
        for (case, settings) in pictures(platform, library) {
            // The other profile runs the factory's workflow as its own.
            let own = vec![Edit::SetHoldMs { ms: 700 }];
            let settings = edited(&settings, WORK, own, platform);
            let known = known(&factory(platform, library), platform);
            let keys = [SWITCH, "ctrl+f8", "ctrl+f7", "t", "e", known.key.as_str()];
            for round in 0..rounds {
                let mut desk = Desk::new(&settings, platform, library);
                let mut said = Vec::new();
                for _ in 0..40 {
                    let what = numbers.below(20);
                    let key = keys[numbers.below(keys.len())];
                    let is_down = desk.down.iter().any(|down| down.combo == key);
                    match what {
                        0..=7 if !is_down => {
                            said.push(format!("{key} down"));
                            desk.press(key);
                        }
                        0..=12 if is_down => {
                            said.push(format!("{key} up"));
                            desk.release(key);
                        }
                        13 => {
                            said.push("time".into());
                            desk.until(desk.now + HOLD_MS + 10);
                        }
                        14 => {
                            let to = desk.shared.app().layer.is_none().then_some(WORK);
                            said.push(format!("profile {to:?}"));
                            desk.profile(to);
                        }
                        15 => {
                            said.push("escape".into());
                            desk.escape();
                        }
                        16 => {
                            let opens = !desk.shared.app().opens;
                            desk.shared.app().opens = opens;
                            said.push(format!("the microphone opens: {opens}"));
                        }
                        17 => {
                            desk.busy = !desk.busy;
                            said.push(format!("busy {}", desk.busy));
                            if desk.state.stage == Stage::Processing && !desk.busy {
                                desk.finish();
                            }
                        }
                        18 if desk.state.stage == Stage::Processing => {
                            said.push("finished".into());
                            desk.finish();
                        }
                        _ => continue,
                    }
                    let what = format!("{case} on {name}, {round}: {said:?}");
                    if desk.records() {
                        let opens = desk.clone();
                        opens.shared.app().opens = true;
                        assert!(a_key_ends_it(&opens), "{what}: nothing ends it");
                    }
                }
                let what = format!("{case} on {name}, {round}: {said:?}");
                let down: Vec<String> = desk.down.iter().map(|one| one.combo.clone()).collect();
                for combo in down {
                    desk.release(&combo);
                }
                while desk.state.stage == Stage::Processing {
                    desk.finish();
                    desk.busy = false;
                }
                if desk.records() {
                    desk.command(Command::Cancel);
                }
                begins_and_ends(&desk.did(), &what);
                let expected = {
                    let mut app = desk.shared.app();
                    let mut anew = app.clone();
                    anew.standing.held.clear();
                    anew.registered.clear();
                    anew.sync();
                    let anew: Vec<String> = anew.registered.keys().cloned().collect();
                    app.sync();
                    (anew, app.registered.keys().cloned().collect::<Vec<_>>())
                };
                assert_eq!(expected.0, expected.1, "{what}");
            }
        }
    });
}

#[path = "workflow_states_drawn_tests.rs"]
mod drawn;
